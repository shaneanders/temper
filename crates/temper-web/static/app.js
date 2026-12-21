// Practice: reveal the Back, then move on, by tapping or with the keyboard.
const back = document.getElementById("back");

if (back) {
  const card = document.getElementById("practice-card");
  const reveal = document.getElementById("reveal");
  const next = document.getElementById("next");

  const show = () => {
    back.hidden = false;
    reveal.hidden = true;
    next.hidden = false;
    next.focus({ preventScroll: true });
  };

  reveal.addEventListener("click", show);
  card.addEventListener("click", (e) => {
    // Leave links alone, and a tap that ends a text selection.
    if (back.hidden && !e.target.closest("a") && getSelection().isCollapsed) show();
  });

  document.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey || e.repeat) return;
    // Space and Enter keep their usual meaning on a focused link or button.
    const onControl = e.target.closest("a, button") && e.target !== next && e.target !== reveal;
    if ((e.key === " " || e.key === "Enter") && !onControl) {
      e.preventDefault();
      if (back.hidden) show();
      else next.click();
    } else if (e.key === "ArrowRight") {
      next.click();
    } else if (e.key === "ArrowLeft") {
      document.getElementById("previous")?.click();
    }
  });
}

// Editor: pick suggested Tags, save with Ctrl+Enter, and ask before leaving
// with unsaved changes.
const editor = document.getElementById("editor");

if (editor) {
  const tags = document.getElementById("tags");
  const suggestions = document.getElementById("suggestions");
  let unsaved = "unsaved" in editor.dataset;

  suggestions.addEventListener("click", (e) => {
    const tag = e.target.closest("[data-tag]")?.dataset.tag;
    if (!tag) return;
    tags.value = tags.value.replace(/[^\s,]*$/, () => `${tag} `);
    tags.focus();
    tags.dispatchEvent(new Event("input", { bubbles: true }));
  });
  editor.addEventListener("input", () => { unsaved = true; });
  editor.addEventListener("submit", () => { unsaved = false; });
  editor.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      editor.requestSubmit();
    }
  });
  addEventListener("beforeunload", (e) => {
    if (unsaved) e.preventDefault();
  });
}

// A second tap on a slow connection would add a Card twice.
const sent = new WeakSet();
document.addEventListener("submit", (e) => {
  if (e.target.method !== "post") return;
  if (sent.has(e.target)) e.preventDefault();
  else {
    // Importing a big package takes a while, and only the button can say so.
    const button = e.target.querySelector("button");
    if (e.target.dataset.busy && button) button.textContent = e.target.dataset.busy;
  }
  sent.add(e.target);
});
// Going back can bring the page back as it was, with its form already sent.
addEventListener("pageshow", (e) => {
  if (e.persisted) document.querySelectorAll("form").forEach((f) => sent.delete(f));
});
