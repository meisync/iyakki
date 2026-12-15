// Replays recorded event sequences of phone keyboards through src/imekeys.js and applies the actions to a model of the computer's text box.
//   node tests/imekeys_js.test.mjs [path to the module]
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import path from "node:path";
const require = createRequire(import.meta.url);
const here = path.dirname(fileURLToPath(import.meta.url));
const Ime = require(process.argv[2] || path.join(here, "../src/imekeys.js"));
let bad = 0;
const ok = (c, m) => { console.log((c ? "OK  " : "BAD ") + m); if (!c) bad++; };

// the computer's text box: text adds characters, Backspace removes one
function run(events) {
  const ime = Ime.create(); let box = "", keys = 0, t = 1000;
  const apply = (r) => { for (const a of r.actions) { if (a.k === "text") box += a.s; else { keys++; if (a.key === "Backspace") box = box.slice(0, -1); else if (a.key === "Enter") box += "\n"; } } };
  for (const [type, ev] of events) { t += 5; const e = { t, ...ev }; apply(type === "keydown" ? ime.keydown(e) : type === "beforeinput" ? ime.beforeinput(e) : type === "compositionstart" ? (ime.compositionstart(e), { actions: [] }) : (ime.compositionend(e), { actions: [] })); }
  return box;
}
const ck = { key: "Unidentified", keyCode: 229 };
const comp = (data) => [["keydown", ck], ["beforeinput", { inputType: "insertCompositionText", data }]];

// Gboard typing "abc" as one composed word: the box is given the whole word each time
ok(run([["compositionstart", {}], ...comp("a"), ...comp("ab"), ...comp("abc"), ["compositionend", {}]]) === "abc", "Gboard composed word abc types abc once");
// then a space commits, and a second word follows
ok(run([["compositionstart", {}], ...comp("hi"), ["compositionend", {}], ["keydown", ck], ["beforeinput", { inputType: "insertText", data: " " }], ["compositionstart", {}], ...comp("yo"), ["compositionend", {}]]) === "hi yo", "two words and a space");
// a keyboard that sends plain insertText per letter (no composition, password boxes)
ok(run(["a", "b", "c"].flatMap((c) => [["keydown", ck], ["beforeinput", { inputType: "insertText", data: c }]])) === "abc", "plain insertText per key types abc");
// a hardware keyboard: keydown with a real key, then insertText
ok(run(["a", "b", "c"].flatMap((c) => [["keydown", { key: c, keyCode: 65 }], ["beforeinput", { inputType: "insertText", data: c }]])) === "abc", "hardware keys type abc");
// hardware: held key repeats once per repeat event
ok(run([1, 2, 3, 4].flatMap(() => [["keydown", { key: "x", keyCode: 88, repeat: true }], ["beforeinput", { inputType: "insertText", data: "x" }]])) === "xxxx", "a held key repeats one char per repeat event");
// backspace: soft keyboard (input only), hardware (keydown then the same event as input)
ok(run([["compositionstart", {}], ...comp("ab"), ["compositionend", {}], ["keydown", { key: "Backspace", keyCode: 229 }], ["beforeinput", { inputType: "deleteContentBackward" }]]) === "a", "soft backspace removes one char");
ok(run([["compositionstart", {}], ...comp("ab"), ["compositionend", {}], ["keydown", { key: "Backspace", keyCode: 8 }], ["beforeinput", { inputType: "deleteContentBackward" }]]) === "a", "hardware backspace removes one char (keydown and its input are one press)");
ok(run([["compositionstart", {}], ...comp("abc"), ["compositionend", {}], ...[1, 2].flatMap(() => [["keydown", { key: "Backspace", keyCode: 8, repeat: true }], ["beforeinput", { inputType: "deleteContentBackward" }]])]) === "a", "held backspace removes one char per repeat");
// backspace inside a composed word
ok(run([["compositionstart", {}], ...comp("abc"), ["beforeinput", { inputType: "deleteContentBackward" }], ...comp("ab"), ["compositionend", {}]]) === "ab", "backspace inside a composition, then the shorter word");
ok(run([["compositionstart", {}], ...comp("abc"), ...comp("ab"), ["compositionend", {}]]) === "ab", "a shorter composition removes the extra char");
// auto-correct: teh becomes the
ok(run([["compositionstart", {}], ...comp("t"), ...comp("te"), ...comp("teh"), ...comp("the"), ["compositionend", {}]]) === "the", "auto-correct replaces the word");
// replacement after commit
ok(run([["compositionstart", {}], ...comp("teh"), ["beforeinput", { inputType: "insertText", data: "the" }], ["compositionend", {}]]) === "the", "a commit with the corrected word replaces the composed one");
// enter
ok(run([["keydown", { key: "Enter", keyCode: 13 }], ["beforeinput", { inputType: "insertLineBreak" }]]) === "\n", "enter is one line break");
ok(run([["keydown", { key: "Enter", keyCode: 229 }], ["beforeinput", { inputType: "insertLineBreak" }]]) === "\n", "soft enter is one line break");
// tab, arrows, modifier combos from the keydown
{
  const i = Ime.create();
  const tab = i.keydown({ key: "Tab", keyCode: 9 }), up = i.keydown({ key: "ArrowUp", keyCode: 38 }), cc = i.keydown({ key: "c", keyCode: 67, ctrlKey: true });
  ok(tab.actions.length === 1 && tab.actions[0].key === "Tab" && tab.cancel, "tab is one key");
  ok(up.actions.length === 1 && up.actions[0].key === "ArrowUp", "arrow is one key");
  ok(cc.actions.length === 1 && cc.actions[0].key === "c" && cc.actions[0].ctrl === true, "ctrl+c is one combo");
  ok(i.keydown({ key: "Shift", keyCode: 16 }).actions.length === 0, "a bare modifier types nothing");
}
// a password of 8 letters on Gboard, letter by letter composition
{
  const w = "hunter22"; const ev = [["compositionstart", {}]];
  for (let n = 1; n <= w.length; n++) ev.push(...comp(w.slice(0, n)));
  ev.push(["compositionend", {}]);
  ok(run(ev) === w && run(ev).length === 8, "an 8-character word grows to exactly 8 characters");
}
// "Typed N characters" since the last Enter, so a person can see a glitch before pressing Enter at a sign-in screen
{
  const i = Ime.create(); const feed = (t, e) => { for (const a of i[t](e).actions) void a; };
  const w = "hunter22"; i.compositionstart();
  for (let n = 1; n <= w.length; n++) i.beforeinput({ inputType: "insertCompositionText", data: w.slice(0, n) });
  i.compositionend();
  ok(typeof i.typed === "function" && i.typed() === 8, "typed() counts 8 for an 8-letter word");
  i.beforeinput({ inputType: "deleteContentBackward" }); ok(typeof i.typed === "function" && i.typed() === 7, "backspace lowers the count");
  i.keydown({ key: "Enter", keyCode: 13 }); ok(typeof i.typed === "function" && i.typed() === 0, "Enter resets the count");
}
console.log(bad ? `${bad} failed` : "all passed");
process.exit(bad ? 1 : 0);
