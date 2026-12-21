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
