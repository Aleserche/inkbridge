#!/usr/bin/env node
// Browserless synthetic test of the standalone page's event, summary, and
// export behavior. It does not emulate Safari or validate physical hardware.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";

class FakeElement {
  constructor(id = "") {
    this.id = id;
    this.listeners = {};
    this.textContent = "";
    this.innerHTML = "";
    this.children = [];
    this.captured = new Set();
    this.firstElementChild = null;
    this.childElementCount = 0;
    this.style = {};
  }
  addEventListener(type, fn) { this.listeners[type] = fn; }
  setPointerCapture(id) { this.captured.add(id); }
  hasPointerCapture(id) { return this.captured.has(id); }
  append(child) {
    this.children.push(child);
    this.childElementCount = this.children.length;
    this.firstElementChild = this.children[0] ?? null;
  }
  remove() {
    this.children.shift();
    this.childElementCount = this.children.length;
    this.firstElementChild = this.children[0] ?? null;
  }
  getBoundingClientRect() { return { left: 0, top: 0 }; }
  querySelectorAll() { return []; }
  click() { this.clicked = true; }
}

const elements = new Map(["#surface", "#summary", "#events", "#export", "#clear"]
  .map(id => [id, new FakeElement(id)]));
const documentListeners = {};
const windowListeners = {};
let exported = null;
const document = {
  visibilityState: "visible",
  querySelector: selector => elements.get(selector),
  createElement: () => new FakeElement("download"),
  addEventListener: (type, fn) => { documentListeners[type] = fn; }
};
class FakeBlob {
  constructor(parts) { this.text = parts.join(""); exported = this; }
}
class PointerEvent {}
PointerEvent.prototype.getCoalescedEvents = function() { return []; };
class Element {}
Element.prototype.setPointerCapture = function() {};
const context = {
  document, navigator: { userAgent:"synthetic-test", platform:"node", language:"en" },
  window: { addEventListener: (type, fn) => { windowListeners[type] = fn; } },
  location: { origin:"http://test.invalid", protocol:"http:" },
  isSecureContext:false, matchMedia:() => ({ matches:false }),
  PointerEvent, Element, Blob:FakeBlob,
  URL:{ createObjectURL:()=>"blob:synthetic", revokeObjectURL:()=>{} },
  performance:{ now:(() => { let n=0; return () => ++n * 10; })() },
  Date, Map, Set, Math, Number, JSON
};

const html = await readFile(new URL("./index.html", import.meta.url), "utf8");
const script = html.split("<script>", 2)[1].split("</script>", 1)[0];
vm.runInNewContext(script, context, { filename:"index.html" });
const surface = elements.get("#surface");
function event(pointerType, pointerId, values = {}) {
  return {
    pointerType, pointerId, clientX:values.x ?? 4, clientY:values.y ?? 5,
    pressure:values.pressure ?? 0, tiltX:values.tiltX ?? 0, tiltY:values.tiltY ?? 0,
    altitudeAngle:values.altitudeAngle ?? 1, azimuthAngle:values.azimuthAngle ?? 0,
    width:1, height:1, buttons:values.buttons ?? 1, isPrimary:pointerId === 1,
    getCoalescedEvents:()=>values.coalesced ?? []
  };
}

surface.listeners.pointerdown(event("pen", 1, { pressure:0 }));
surface.listeners.pointermove(event("pen", 1, {
  pressure:0.7, tiltX:23, tiltY:-14,
  coalesced:[{}, {}, {}]
}));
surface.listeners.pointerdown(event("mouse", 2));
surface.listeners.pointermove(event("mouse", 2));
windowListeners.blur();
elements.get("#export").onclick();

assert.ok(exported, "export click should produce a JSON Blob");
const result = JSON.parse(exported.text);
assert.equal(result.format, "inkbridge-pointer-diagnostic-v1");
assert.equal(result.samples.length, 4);
assert.deepEqual([...new Set(result.samples.map(s => s.pointerType))].sort(), ["mouse", "pen"]);
assert.equal(result.samples[1].coalescedCount, 3);
assert.equal(result.samples[0].captured, true);
assert.match(elements.get("#events").textContent, /p=0\.7 tilt=23,-14/);
assert.equal(result.samples[1].pressure, 0.7);
assert.equal(result.samples[1].tiltX, 23);
assert.equal(result.summary.statistics.pressure.meaningfulVariation, "varied, physical support not confirmed");
assert.ok(result.summary.eventRateHz > 0);
assert.ok(result.summary.anomalies.some(a => a.note.includes("no pointerup")));
assert.ok(elements.get("#summary").innerHTML.includes("Pen semantics observed"));

elements.get("#clear").onclick();
surface.listeners.pointerdown(event("mouse", 9));
assert.ok(elements.get("#summary").innerHTML.includes("MOUSE ONLY"));
assert.ok(elements.get("#events").textContent.includes("mouse#9"));

console.log(`R01/R03 synthetic diagnostic test passed (${result.samples.length} samples, two pointer types, export, lifecycle anomaly, mouse fallback).`);
