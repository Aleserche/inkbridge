#!/usr/bin/env node
// Browserless client contract test. It checks the client protocol and pointer
// filtering, not Safari behavior or physical Pencil hardware.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";

class FakeElement {
  constructor() {
    this.listeners = new Map();
    this.dataset = {};
    this.value = "";
    this.textContent = "";
    this.captured = new Set();
  }

  addEventListener(type, callback) {
    this.listeners.set(type, callback);
  }

  setPointerCapture(pointerId) {
    this.captured.add(pointerId);
  }
}

const form = new FakeElement();
const codeInput = new FakeElement();
const status = new FakeElement();
const surface = new FakeElement();
const elements = new Map([
  ["#pair-form", form],
  ["#pairing-code", codeInput],
  ["#status", status],
  ["#surface", surface],
]);
const windowListeners = new Map();
let fetchRequest;
const sockets = [];

class FakeWebSocket {
  static OPEN = 1;

  constructor(url) {
    this.url = url;
    this.readyState = 0;
    this.listeners = new Map();
    this.sent = [];
    sockets.push(this);
  }

  addEventListener(type, callback) {
    this.listeners.set(type, callback);
  }

  send(text) {
    this.sent.push(text);
  }

  close() {
    this.readyState = 3;
    this.listeners.get("close")?.();
  }

  open() {
    this.readyState = FakeWebSocket.OPEN;
    this.listeners.get("open")?.();
  }

  receive(value) {
    this.listeners.get("message")?.({ data: JSON.stringify(value) });
  }
}

const context = {
  document: { querySelector: selector => elements.get(selector) },
  window: {
    isSecureContext: false,
    PointerEvent: function FakePointerEvent() {},
    addEventListener: (type, callback) => windowListeners.set(type, callback),
  },
  location: { protocol: "http:", host: "inkbridge.test:8080" },
  WebSocket: FakeWebSocket,
  fetch: async (url, options) => {
    fetchRequest = { url, options };
    return {
      ok: true,
      json: async () => ({ credential: "a".repeat(64), expires_in_ms: 60_000 }),
    };
  },
  Math,
  JSON,
  String,
};

const source = await readFile(new URL("./app.js", import.meta.url), "utf8");
vm.runInNewContext(source, context, { filename: "app.js" });

codeInput.value = "12345678";
await form.listeners.get("submit")({ preventDefault() {} });
assert.equal(fetchRequest.url, "/api/pair");
assert.equal(fetchRequest.options.cache, "no-store");
assert.equal(fetchRequest.options.body, JSON.stringify({ code: "12345678" }));
assert.equal(codeInput.value, "");
assert.equal(sockets.length, 1);
assert.equal(sockets[0].url, "ws://inkbridge.test:8080/ws");

const socket = sockets[0];
socket.open();
assert.deepEqual(JSON.parse(socket.sent[0]), {
  type: "authorize",
  credential: "a".repeat(64),
});
socket.receive({ type: "authorized", session_id: "session-test" });
assert.equal(surface.dataset.connected, "true");
assert.match(status.textContent, /unencrypted HTTP\/WS/i);

const event = (pointerType, pointerId, clientX, clientY, pressure = 0.5) => ({
  pointerType,
  pointerId,
  clientX,
  clientY,
  pressure,
  tiltX: -20,
  tiltY: 15,
  preventDefault() {},
});

surface.listeners.get("pointerdown")(event("mouse", 8, 20, 30));
assert.equal(socket.sent.length, 1, "mouse input must not be forwarded");
surface.listeners.get("pointerdown")(event("touch", 7, 20, 30));
assert.equal(socket.sent.length, 1, "finger input must not be forwarded before threshold");
surface.listeners.get("pointerup")(event("touch", 7, 20, 30));

surface.listeners.get("pointerdown")(event("pen", 9, 60, 70, 0.25));
assert.ok(surface.captured.has(9));
const initialContact = JSON.parse(socket.sent[1]).sample;
assert.equal(initialContact.dx, 0, "contact baseline must not move the pointer");
assert.equal(initialContact.dy, 0, "contact baseline must not move the pointer");
surface.listeners.get("pointermove")(event("pen", 9, 110, 95, 0.75));
surface.listeners.get("pointerup")(event("pen", 9, 110, 95, 0));
surface.listeners.get("pointerdown")(event("pen", 9, 350, -80));
surface.listeners.get("pointermove")(event("pen", 9, 345, -60));
surface.listeners.get("pointerup")(event("pen", 9, 345, -60, 0));
assert.equal(socket.sent.length, 7);

const samples = socket.sent.slice(1).map(text => JSON.parse(text));
assert.deepEqual(samples.map(message => message.type), [
  "pen_sample",
  "pen_sample",
  "pen_sample",
  "pen_sample",
  "pen_sample",
  "pen_sample",
]);
assert.deepEqual(samples.map(message => message.sample.sequence), [0, 1, 2, 3, 4, 5]);
assert.deepEqual(samples.map(message => message.sample.contact), [
  "contact",
  "contact",
  "out_of_range",
  "contact",
  "contact",
  "out_of_range",
]);
assert.equal(samples[1].sample.dx, 50);
assert.equal(samples[1].sample.dy, 25);
assert.equal(samples[2].sample.dx, 0, "pointer up must not add an unobserved delta");
assert.equal(samples[2].sample.dy, 0, "pointer up must not add an unobserved delta");
assert.equal(samples[3].sample.dx, 0, "re-contact establishes a fresh baseline");
assert.equal(samples[3].sample.dy, 0, "re-contact establishes a fresh baseline");
assert.equal(samples[4].sample.dx, -5);
assert.equal(samples[4].sample.dy, 20);
assert.ok(samples.every(({ sample }) => !("pressure" in sample) && !("tilt_x" in sample)));
assert.equal(samples[0].sample.session_id, "session-test");

let nextSequence = 6;
const takeInput = (from) => {
  const messages = socket.sent.slice(from).map(text => JSON.parse(text));
  for (const message of messages) {
    assert.ok(message.type === "pen_sample" || message.type === "touch_move");
    assert.equal(
      message.sample.sequence,
      nextSequence,
      `input sequence must stay ordered across pen and touch (${message.type})`,
    );
    nextSequence += 1;
  }
  return messages;
};

let mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 20, 100, 100));
surface.listeners.get("pointermove")(event("touch", 20, 105, 100));
surface.listeners.get("pointermove")(event("touch", 20, 105, 105));
surface.listeners.get("pointerup")(event("touch", 20, 105, 105));
let messages = takeInput(mark);
assert.equal(messages.length, 0, "tap and sub-threshold movement must not emit input");

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 21, 100, 100));
surface.listeners.get("pointermove")(event("touch", 21, 105, 100));
assert.equal(socket.sent.length, mark, "pre-threshold touch delta must be discarded");
surface.listeners.get("pointermove")(event("touch", 21, 106, 106));
surface.listeners.get("pointermove")(event("touch", 21, 120, 110));
surface.listeners.get("pointerup")(event("touch", 21, 120, 110));
messages = takeInput(mark);
assert.equal(messages.length, 2, "touch gesture sends only movement, without contact or release");
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: {
    session_id: "session-test",
    sequence: 6,
    dx: 1,
    dy: 6,
  },
});
assert.deepEqual(messages[1], {
  type: "touch_move",
  sample: {
    session_id: "session-test",
    sequence: 7,
    dx: 14,
    dy: 4,
  },
});

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 22, 0, 0));
surface.listeners.get("pointermove")(event("touch", 22, 8, 0));
surface.listeners.get("pointerup")(event("touch", 22, 8, 0));
messages = takeInput(mark);
assert.equal(messages.length, 1, "movement of exactly 8 CSS pixels activates touch navigation");
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 8, dx: 8, dy: 0 },
});

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 23, 0, 0));
surface.listeners.get("pointermove")(event("touch", 23, 1000, -900));
surface.listeners.get("pointermove")(event("touch", 23, 900, -800));
surface.listeners.get("pointerup")(event("touch", 23, 900, -800));
messages = takeInput(mark);
assert.equal(messages.length, 2);
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 9, dx: 512, dy: -512 },
});
assert.deepEqual(messages[1], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 10, dx: -100, dy: 100 },
});

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 30, 200, 200));
surface.listeners.get("pointermove")(event("touch", 30, 204, 200));
surface.listeners.get("pointerdown")(event("touch", 31, 300, 300));
surface.listeners.get("pointermove")(event("touch", 30, 230, 200));
surface.listeners.get("pointermove")(event("touch", 31, 340, 300));
surface.listeners.get("pointerup")(event("touch", 30, 230, 200));
surface.listeners.get("pointermove")(event("touch", 31, 360, 300));
surface.listeners.get("pointercancel")(event("touch", 31, 360, 300));
messages = takeInput(mark);
assert.equal(messages.length, 0, "multi-touch gesture must remain suppressed until all touches end");

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 32, 0, 0));
surface.listeners.get("pointermove")(event("touch", 32, 10, 0));
surface.listeners.get("pointerup")(event("touch", 32, 10, 0));
messages = takeInput(mark);
assert.equal(messages.length, 1, "fresh gesture after multi-touch group must work");
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 11, dx: 10, dy: 0 },
});

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 40, 400, 300));
surface.listeners.get("pointermove")(event("touch", 40, 410, 300));
const activatedCount = socket.sent.length;
assert.equal(activatedCount, mark + 1, "single touch crossing threshold emits one sample");
surface.listeners.get("pointerdown")(event("touch", 41, 500, 300));
assert.equal(socket.sent.length, activatedCount, "second touch must stop navigation immediately");
surface.listeners.get("pointermove")(event("touch", 40, 450, 300));
surface.listeners.get("pointermove")(event("touch", 41, 530, 300));
surface.listeners.get("pointerup")(event("touch", 40, 450, 300));
surface.listeners.get("pointermove")(event("touch", 41, 550, 300));
assert.equal(socket.sent.length, activatedCount, "suppressed gesture must not resume when one touch ends");
surface.listeners.get("pointercancel")(event("touch", 41, 550, 300));
messages = takeInput(mark);
assert.equal(messages.length, 1, "activated touch movement before second touch remains the only sample");
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 12, dx: 10, dy: 0 },
});

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 42, 0, 0));
surface.listeners.get("pointermove")(event("touch", 42, 12, 0));
surface.listeners.get("pointercancel")(event("touch", 42, 12, 0));
messages = takeInput(mark);
assert.equal(messages.length, 1, "pointercancel must not emit a touch release message");
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 13, dx: 12, dy: 0 },
});

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("pen", 90, 10, 20, 0.5));
surface.listeners.get("pointerdown")(event("touch", 50, 600, 600));
surface.listeners.get("pointermove")(event("touch", 50, 620, 600));
surface.listeners.get("pointermove")(event("pen", 90, 25, 35, 0.5));
surface.listeners.get("pointermove")(event("touch", 50, 650, 600));
surface.listeners.get("pointerup")(event("pen", 90, 25, 35, 0));
surface.listeners.get("pointermove")(event("touch", 50, 660, 600));
messages = takeInput(mark);
assert.equal(messages.length, 3, "touch overlapping Pencil must emit no touch movement");
assert.deepEqual(messages, [
  {
    type: "pen_sample",
    sample: { session_id: "session-test", sequence: 14, dx: 0, dy: 0, contact: "contact" },
  },
  {
    type: "pen_sample",
    sample: { session_id: "session-test", sequence: 15, dx: 15, dy: 15, contact: "contact" },
  },
  {
    type: "pen_sample",
    sample: { session_id: "session-test", sequence: 16, dx: 0, dy: 0, contact: "out_of_range" },
  },
]);

mark = socket.sent.length;
surface.listeners.get("pointerup")(event("touch", 50, 660, 600));
assert.equal(socket.sent.length, mark, "ending suppressed touch must not emit input");
surface.listeners.get("pointerdown")(event("touch", 51, 0, 0));
surface.listeners.get("pointermove")(event("touch", 51, 9, 0));
surface.listeners.get("pointerup")(event("touch", 51, 9, 0));
messages = takeInput(mark);
assert.equal(messages.length, 1, "fresh touch after Pencil-overlap group must work");
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 17, dx: 9, dy: 0 },
});

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 60, 700, 700));
surface.listeners.get("pointermove")(event("touch", 60, 710, 700));
const touchBeforePen = socket.sent.length;
assert.equal(touchBeforePen, mark + 1, "touch navigation activates before Pencil contact");
surface.listeners.get("pointerdown")(event("pen", 95, 50, 60, 0.5));
assert.equal(socket.sent.length, touchBeforePen + 1, "Pencil contact must still be forwarded");
surface.listeners.get("pointermove")(event("touch", 60, 730, 700));
surface.listeners.get("pointermove")(event("pen", 95, 65, 80, 0.5));
surface.listeners.get("pointermove")(event("touch", 60, 740, 700));
surface.listeners.get("pointerup")(event("pen", 95, 65, 80, 0));
surface.listeners.get("pointermove")(event("touch", 60, 750, 700));
messages = takeInput(mark);
assert.equal(messages.length, 4, "touch must be cancelled by Pencil without altering Pencil samples");
assert.deepEqual(messages, [
  {
    type: "touch_move",
    sample: { session_id: "session-test", sequence: 18, dx: 10, dy: 0 },
  },
  {
    type: "pen_sample",
    sample: { session_id: "session-test", sequence: 19, dx: 0, dy: 0, contact: "contact" },
  },
  {
    type: "pen_sample",
    sample: { session_id: "session-test", sequence: 20, dx: 15, dy: 20, contact: "contact" },
  },
  {
    type: "pen_sample",
    sample: { session_id: "session-test", sequence: 21, dx: 0, dy: 0, contact: "out_of_range" },
  },
]);

mark = socket.sent.length;
surface.listeners.get("pointercancel")(event("touch", 60, 750, 700));
assert.equal(socket.sent.length, mark, "cancelling suppressed touch must not emit input");
surface.listeners.get("pointerdown")(event("touch", 61, 0, 0));
surface.listeners.get("pointermove")(event("touch", 61, 11, 0));
surface.listeners.get("pointerup")(event("touch", 61, 11, 0));
messages = takeInput(mark);
assert.equal(messages.length, 1, "fresh touch after Pencil cancellation must work");
assert.deepEqual(messages[0], {
  type: "touch_move",
  sample: { session_id: "session-test", sequence: 22, dx: 11, dy: 0 },
});

assert.doesNotMatch(source, /localStorage|sessionStorage/);
assert.doesNotMatch(source, /console\./);
assert.doesNotMatch(socket.url, /credential|12345678/);
assert.doesNotMatch(fetchRequest.url, /credential|12345678/);

mark = socket.sent.length;
surface.listeners.get("pointerdown")(event("touch", 70, 800, 800));
surface.listeners.get("pointermove")(event("touch", 70, 815, 800));
assert.equal(socket.sent.length, mark + 1, "touch navigation active before disconnect");
windowListeners.get("pagehide")();
assert.equal(socket.readyState, 3);
assert.equal(surface.dataset.connected, "false");
assert.equal(socket.sent.length, mark + 1, "disconnect must not emit a touch release message");
surface.listeners.get("pointerup")(event("touch", 70, 815, 800));
messages = takeInput(mark);
assert.deepEqual(messages, [
  {
    type: "touch_move",
    sample: { session_id: "session-test", sequence: 23, dx: 15, dy: 0 },
  },
]);

codeInput.value = "87654321";
await form.listeners.get("submit")({ preventDefault() {} });
assert.equal(sockets.length, 2);
assert.equal(sockets[1].sent.length, 0, "reconnect must not send input before authorization");
sockets[1].open();
assert.equal(JSON.parse(sockets[1].sent[0]).type, "authorize");
assert.equal(surface.dataset.connected, "false");
sockets[1].receive({ type: "authorized", session_id: "session-reconnect" });
surface.listeners.get("pointerdown")(event("touch", 71, 0, 0));
surface.listeners.get("pointermove")(event("touch", 71, 8, 0));
surface.listeners.get("pointerup")(event("touch", 71, 8, 0));
assert.equal(sockets[1].sent.length, 2, "fresh touch after reconnect must send one movement");
assert.deepEqual(JSON.parse(sockets[1].sent[1]), {
  type: "touch_move",
  sample: { session_id: "session-reconnect", sequence: 0, dx: 8, dy: 0 },
});

const html = await readFile(new URL("./index.html", import.meta.url), "utf8");
assert.match(html, /UNENCRYPTED DIAGNOSTIC MODE/);
assert.match(html, /Do not use on shared or untrusted networks/);

context.window.PointerEvent = undefined;
vm.runInNewContext(source, context, { filename: "app.js" });
assert.match(status.textContent, /input unavailable.*Pointer Events/i);
codeInput.value = "12345678";
await form.listeners.get("submit")({ preventDefault() {} });
assert.equal(sockets.length, 2, "unsupported browser must not connect");
console.log("InkBridge browser-client synthetic contract test passed.");
