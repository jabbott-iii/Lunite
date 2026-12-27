// Colors the code and adds the copy buttons, on every page. The pages read without it.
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
