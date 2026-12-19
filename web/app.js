"use strict";

(() => {
  const form = document.querySelector("#pair-form");
  const codeInput = document.querySelector("#pairing-code");
  const status = document.querySelector("#status");
  const surface = document.querySelector("#surface");
  const pointerEventsAvailable = typeof window.PointerEvent === "function";

  let credential = null;
  let sessionId = null;
  let socket = null;
  let pointerId = null;
  let pointerX = null;
  let pointerY = null;
  const activeTouches = new Set();
  let touchPointerId = null;
  let touchStartX = null;
  let touchStartY = null;
  let touchX = null;
  let touchY = null;
  let touchActive = false;
  let touchSuppressed = false;
  let sequence = 0;
  let connected = false;
  const MAX_DELTA_PER_SAMPLE = 512;
  const TOUCH_ACTIVATION_DISTANCE = 8;

  function setStatus(message, isConnected = false) {
    status.textContent = message;
    surface.dataset.connected = String(isConnected);
    connected = isConnected;
  }

  if (!pointerEventsAvailable) {
    setStatus("Apple Pencil input unavailable: this browser does not support Pointer Events.");
  }

  function boundDelta(value) {
    return Math.max(-MAX_DELTA_PER_SAMPLE, Math.min(MAX_DELTA_PER_SAMPLE, value));
  }

  function sendSample(dx, dy, contact) {
    if (!connected || !socket || socket.readyState !== WebSocket.OPEN || !sessionId) {
      return;
    }
    socket.send(JSON.stringify({
      type: "pen_sample",
      sample: {
        session_id: sessionId,
        sequence: sequence++,
        dx: boundDelta(dx),
        dy: boundDelta(dy),
        contact,
      },
    }));
  }

  function sendTouchMove(dx, dy) {
    if (!connected || !socket || socket.readyState !== WebSocket.OPEN || !sessionId) {
      return;
    }
    socket.send(JSON.stringify({
      type: "touch_move",
      sample: {
        session_id: sessionId,
        sequence: sequence++,
        dx: boundDelta(dx),
        dy: boundDelta(dy),
      },
    }));
  }

  function resetTouchGesture() {
    activeTouches.clear();
    touchPointerId = null;
    touchStartX = null;
    touchStartY = null;
    touchX = null;
    touchY = null;
    touchActive = false;
    touchSuppressed = false;
  }

  function suppressTouchGesture() {
    touchPointerId = null;
    touchStartX = null;
    touchStartY = null;
    touchX = null;
    touchY = null;
    touchActive = false;
    touchSuppressed = true;
  }

  function startTouch(event) {
    if (!connected) {
      return;
    }
    event.preventDefault();
    activeTouches.add(event.pointerId);
    surface.setPointerCapture(event.pointerId);
    if (activeTouches.size > 1 || pointerId !== null) {
      suppressTouchGesture();
      return;
    }
    touchPointerId = event.pointerId;
    touchStartX = event.clientX;
    touchStartY = event.clientY;
    touchX = event.clientX;
    touchY = event.clientY;
    touchActive = false;
    touchSuppressed = false;
  }

  function moveTouch(event) {
    if (!activeTouches.has(event.pointerId)) {
      return;
    }
    event.preventDefault();
    if (touchSuppressed || activeTouches.size !== 1 || event.pointerId !== touchPointerId) {
      return;
    }
    const dx = event.clientX - touchX;
    const dy = event.clientY - touchY;
    touchX = event.clientX;
    touchY = event.clientY;
    if (!touchActive) {
      const totalDx = event.clientX - touchStartX;
      const totalDy = event.clientY - touchStartY;
      if (Math.hypot(totalDx, totalDy) < TOUCH_ACTIVATION_DISTANCE) {
        return;
      }
      touchActive = true;
    }
    sendTouchMove(dx, dy);
  }

  function finishTouch(event) {
    if (!activeTouches.delete(event.pointerId)) {
      return;
    }
    event.preventDefault();
    if (activeTouches.size === 0) {
      resetTouchGesture();
    } else {
      suppressTouchGesture();
    }
  }

  function connectControlChannel(token) {
    socket = new WebSocket(`ws://${location.host}/ws`);
    socket.addEventListener("open", () => {
      socket.send(JSON.stringify({ type: "authorize", credential: token }));
    }, { once: true });
    socket.addEventListener("message", (event) => {
      let message;
      try {
        message = JSON.parse(event.data);
      } catch {
        socket.close();
        return;
      }
      if (message.type === "authorized" && typeof message.session_id === "string") {
        sessionId = message.session_id;
        sequence = 0;
        setStatus("Connected over unencrypted HTTP/WS. Pencil draws; one-finger drag moves without clicking.", true);
      }
    });
    socket.addEventListener("close", () => {
      pointerId = null;
      pointerX = null;
      pointerY = null;
      resetTouchGesture();
      sessionId = null;
      credential = null;
      setStatus("Disconnected. Pair again to reconnect.");
    });
    socket.addEventListener("error", () => {
      setStatus("Unencrypted WebSocket connection failed. Check the connection and pair again.");
    });
  }

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (!pointerEventsAvailable) {
      setStatus("Apple Pencil input unavailable: this browser does not support Pointer Events.");
      return;
    }
    setStatus("Pairing…");
    try {
      const response = await fetch("/api/pair", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        cache: "no-store",
        body: JSON.stringify({ code: codeInput.value }),
      });
      if (!response.ok) {
        setStatus("Pairing rejected. Check the code and retry.");
        return;
      }
      const result = await response.json();
      credential = result.credential;
      codeInput.value = "";
      if (typeof credential !== "string" || credential.length < 32) {
        credential = null;
        setStatus("Invalid pairing response.");
        return;
      }
      connectControlChannel(credential);
    } catch {
      credential = null;
      setStatus("Pairing failed. Check the connection and retry.");
    }
  });

  surface.addEventListener("pointerdown", (event) => {
    if (event.pointerType === "touch") {
      startTouch(event);
      return;
    }
    if (event.pointerType !== "pen") {
      status.textContent = "No Apple Pencil input received. Use Apple Pencil in a browser that delivers pen Pointer Events.";
      return;
    }
    if (!connected || pointerId !== null) {
      return;
    }
    event.preventDefault();
    if (activeTouches.size > 0) {
      suppressTouchGesture();
    }
    pointerId = event.pointerId;
    pointerX = event.clientX;
    pointerY = event.clientY;
    surface.setPointerCapture(pointerId);
    sendSample(0, 0, "contact");
  });

  surface.addEventListener("pointermove", (event) => {
    if (event.pointerType === "touch") {
      moveTouch(event);
      return;
    }
    if (event.pointerType === "pen" && event.pointerId === pointerId) {
      event.preventDefault();
      const dx = event.clientX - pointerX;
      const dy = event.clientY - pointerY;
      pointerX = event.clientX;
      pointerY = event.clientY;
      sendSample(dx, dy, "contact");
    }
  });

  function finishPointer(event) {
    if (event.pointerType === "touch") {
      finishTouch(event);
      return;
    }
    if (event.pointerType !== "pen" || event.pointerId !== pointerId) {
      return;
    }
    event.preventDefault();
    sendSample(0, 0, "out_of_range");
    pointerId = null;
    pointerX = null;
    pointerY = null;
  }

  surface.addEventListener("pointerup", finishPointer);
  surface.addEventListener("pointercancel", finishPointer);
  window.addEventListener("pagehide", () => socket?.close(), { once: true });
})();
