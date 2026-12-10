import assert from "node:assert/strict";
import { test } from "node:test";
import { installFakeDom } from "./fakedom.mjs";

test("the hidden Hub releases retired canvas pixels and pointer tracking", async () => {
  const dom = installFakeDom();
  const root = dom.root();
  globalThis.Element = root.constructor;
  Object.defineProperty(Element.prototype, "isConnected", { get() { return root.contains(this); } });
  globalThis.HTMLCanvasElement = class Canvas extends Element {
    width = 300;
    height = 150;
    clientWidth = 120;
    clientHeight = 75;
    constructor() { super("canvas"); }
    getBoundingClientRect() { return { left: 0, top: 0, width: 120, height: 75, right: 120, bottom: 75 }; }
    getContext() { return null; }
  };
  const pointer = new Set();
  window.addEventListener = (name, listener) => { if (name === "pointermove") pointer.add(listener); };
  window.removeEventListener = (name, listener) => { if (name === "pointermove") pointer.delete(listener); };
  window.innerWidth = window.innerHeight = 500;
  document.visibilityState = "visible";
  document.addEventListener = () => {};
  const frames = new Map();
  let frameId = 0;
  globalThis.requestAnimationFrame = (run) => { frames.set(++frameId, run); return frameId; };
  globalThis.cancelAnimationFrame = (id) => frames.delete(id);
  let observe;
  globalThis.MutationObserver = class Observer {
    constructor(run) { observe = run; }
    observe() {}
  };
  const { liveMochi, setWindowShown, watchCanvases } = await import("../src/hub/hero.ts");
  const globalListeners = pointer.size;
  const render = () => {
    const pending = [...frames.values()];
    frames.clear();
    pending.forEach((draw) => draw(performance.now()));
  };
  const canvas = new HTMLCanvasElement();
  liveMochi(canvas);
  assert.equal(pointer.size, globalListeners, "a draft must have no window pointer listener");
  watchCanvases?.(root);

  const mount = (node) => {
    root.append(node);
    observe([{ addedNodes: [node], removedNodes: [] }]);
  };
  const page = dom.root();
  page.append(canvas);
  mount(page);
  setWindowShown(true);
  render();
  assert.equal(pointer.size, globalListeners + 1);
  assert.deepEqual([canvas.width, canvas.height], [120, 75]);

  // A move within one mutation batch leaves the same canvas and listener live.
  root.removeChild(page);
  root.append(page);
  observe([{ addedNodes: [page], removedNodes: [page] }]);
  assert.deepEqual([canvas.width, canvas.height], [120, 75]);
  assert.equal(pointer.size, globalListeners + 1);

  setWindowShown(false);
  root.removeChild(page);
  observe([{ addedNodes: [], removedNodes: [page] }]);
  assert.equal(frames.size, 0);
  assert.deepEqual([canvas.width, canvas.height], [0, 0]);
  assert.equal(pointer.size, globalListeners);

  // View elements can be mounted again without accumulating a second listener.
  mount(page);
  setWindowShown(true);
  render();
  assert.deepEqual([canvas.width, canvas.height], [120, 75]);
  assert.equal(pointer.size, globalListeners + 1);
  setWindowShown(false);
});
