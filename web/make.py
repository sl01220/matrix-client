"""Builds web/index.html: the real app's UI (the same Rust code), playable in a browser."""
import base64, os, struct
h = os.path.dirname(os.path.abspath(__file__)) + "/"
b = lambda p: base64.b64encode(open(h + p, "rb").read()).decode()
def wav(n):
    d = open(h + f"../assets/{n}.s16", "rb").read()
    return base64.b64encode(b"RIFF" + struct.pack("<I", 36 + len(d)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, 48000, 96000, 2, 16) + b"data" + struct.pack("<I", len(d)) + d).decode()
page = """<!doctype html><html lang="en"><meta charset="utf-8"><title>Matrix Client</title>
<style>body{margin:0;background:#000;color:#2fae55;font:15px/1.5 ui-monospace,monospace;display:grid;place-content:center;min-height:100vh}
canvas{image-rendering:pixelated;width:min(960px,96vw);display:block;outline:none;border:1px solid #0d3a1c}</style>
<main><canvas width="320" height="170" tabindex="0" aria-label="Matrix Client screen"></canvas><p>Arrows, Enter and Esc. Type in a chat. 4 searches, 5 starts a chat, 8 opens the menu. The people are made up. Held to 40 frames a second, like the CPZ.</p></main>
<script>const A=[%A%].map(s=>'data:audio/wav;base64,'+s),c=document.querySelector('canvas'),g=c.getContext('2d');
WebAssembly.instantiate(Uint8Array.from(atob('%W%'),x=>x.charCodeAt(0))).then(({instance:{exports:x}})=>{
const N=['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','Enter','Escape','Backspace','Tab'];
c.onkeydown=e=>{if(e.ctrlKey||e.metaKey||e.altKey)return;const i=N.indexOf(e.key);if(i>=0)x.key(0x110000+i);else if([...e.key].length===1)x.key(e.key.codePointAt(0));else return;e.preventDefault()};
let last=performance.now();const f=t=>{requestAnimationFrame(f);const d=t-last;if(d<24)return;last=t;const p=x.step(Math.min(d,60));
if(p)g.putImageData(new ImageData(new Uint8ClampedArray(x.memory.buffer,p,320*170*4),320,170),0,0);let s;while((s=x.sound())>=0)new Audio(A[s]).play().catch(()=>{})};requestAnimationFrame(f);c.focus()})</script></html>"""
page = page.replace("%A%", ",".join(f"'{wav(n)}'" for n in ("move", "open", "back", "ok", "error", "msg"))).replace("%W%", b("../target/w/wasm32-unknown-unknown/release/mxui.wasm"))
open(h + "index.html", "w").write(page); print(len(page) // 1024, "KB")
