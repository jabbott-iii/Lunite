// Colors the code, draws the charts from benchmarks.js, and adds the copy buttons. The page reads
// without it, except for the charts.
"use strict";

// Escapes text for HTML.
const safe = (text) => String(text).replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

// Each language's tokens, as one pattern whose named groups are the classes in style.css.
const LIT = /(?<c>--.*)|(?<s>f?"(?:[^"\\]|\\.)*")|(?<k>\b(?:and|break|do|else|elseif|end|false|for|function|global|goto|if|in|is|local|nil|nonlocal|not|or|return|then|true|while)\b)|(?<n>\b\d[\d_.]*)|(?<f>\b\w+(?=\())/g;
const RUST = /(?<c>\/\/.*)|(?<s>"(?:[^"\\]|\\.)*")|(?<k>\b(?:else|fn|for|if|let|mut|use|while)\b)|(?<n>\b\d[\d_]*)|(?<f>\b\w+!?(?=\())/g;
const REPORT = /(?<hint>= hint: .*)|(?<caret>\^+)/g;

function color(element, pattern) {
  let html = "", end = 0;
  const text = element.textContent;
  for (const match of text.matchAll(pattern)) {
    const [name] = Object.entries(match.groups).find(([, value]) => value !== undefined);
    html += `${safe(text.slice(end, match.index))}<span class="${name}">${safe(match[0])}</span>`;
    end = match.index + match[0].length;
  }
  element.innerHTML = html + safe(text.slice(end));
}

for (const code of document.querySelectorAll(".code code")) {
  color(code, code.parentElement.dataset.language === "rust" ? RUST : LIT);
}
for (const samp of document.querySelectorAll(".run samp")) color(samp, REPORT);

for (const shell of document.querySelectorAll(".shell")) {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = "Copy";
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(shell.querySelector("code").textContent);
      button.textContent = "Copied";
    } catch {
      button.textContent = "Press Ctrl+C";
      getSelection().selectAllChildren(shell.querySelector("code"));
    }
    setTimeout(() => { button.textContent = "Copy"; }, 2000);
  });
  shell.append(button);
}

const languages = Object.entries(BENCHMARKS.languages);
const JIT = ["LuaJIT", "Node.js"];
const PROGRAMS = {
  all: "All five",
  loop: "Add 10,000,000 times",
  fib: "Recursive fib(30)",
  sieve: "Primes below 2,000,000",
  words: "Count 500,000 words",
  objects: "Make 1,000,000 objects",
};
const mean = (values) => Math.exp(values.reduce((sum, v) => sum + Math.log(v), 0) / values.length);
const time = (language, program) =>
  program === "all" ? mean(Object.values(language.ms)) : language.ms[program];
const megabytes = (kib) => (kib * 1024) / 1e6;
const show = (value, digits = value < 20 ? 1 : 0) =>
  value.toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits });

// Draws a bar for each language, the shortest first, with `digits` decimals in each value.
function draw(chart, measure, unit, digits) {
  const rows = languages.map(([name, data]) => [name, measure(data)]).sort((a, b) => a[1] - b[1]);
  const most = rows.at(-1)[1];
  const ours = rows.find(([name]) => name === "Lunite")[1];
  chart.innerHTML = rows.map(([name, value]) => {
    const ratio = value < ours ? `Lunite’s is ${show(ours / value)} times this` : `${show(value / ours)} times Lunite’s`;
    const tip = name === "Lunite" ? "" : `<span class="tip">${show(value)} ${unit}: ${ratio}</span>`;
    return `<div class="row${name === "Lunite" ? " ours" : ""}"><span class="name">${name}${JIT.includes(name) && chart.dataset.chart === "time" ? " <small>JIT</small>" : ""}</span><span class="track"><i style="width:${(100 * value) / most}%"></i></span><span class="value">${show(value, digits)}</span>${tip}</div>`;
  }).join("");
}

const chart = (name) => document.querySelector(`[data-chart=${name}]`);
draw(chart("start"), (language) => language.start_ms, "ms", 1);
draw(chart("memory"), (language) => megabytes(language.start_kib), "MB", 1);

const picker = document.querySelector(".picker");
picker.innerHTML = Object.entries(PROGRAMS)
  .map(([key, label]) => `<button type="button" value="${key}">${label}</button>`).join("");
function pick(program) {
  for (const button of picker.children) button.setAttribute("aria-pressed", button.value === program);
  draw(chart("time"), (language) => time(language, program), "ms");
}
picker.addEventListener("click", (event) => {
  if (event.target.value) pick(event.target.value);
});
pick("all");

const heads = ["Language", "Version", "Start, ms", "At rest, MB", ...Object.values(PROGRAMS).slice(1).map((label) => `${label}, ms`), "Most memory, MB"];
document.querySelector("#numbers").innerHTML = `<thead><tr>${heads.map((head) => `<th scope="col">${head}</th>`).join("")}</tr></thead><tbody>${languages.map(([name, data]) => {
  const cells = [data.start_ms, megabytes(data.start_kib), ...Object.values(data.ms), megabytes(Math.max(...Object.values(data.peak_kib)))];
  return `<tr><th scope="row">${name}</th><td>${safe(data.version)}</td>${cells.map((value) => `<td>${show(value, 1)}</td>`).join("")}</tr>`;
}).join("")}</tbody>`;
