const screenLink = document.querySelector(".screen");
const screenshot = document.querySelector("#shot");
const links = document.querySelectorAll("figcaption a");

for (const link of links) {
  link.addEventListener("click", event => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    event.preventDefault();
    for (const item of links) item.removeAttribute("aria-current");
    link.setAttribute("aria-current", "true");
    screenLink.href = screenshot.src = link.href;
    screenshot.alt = link.dataset.alt;
  });
}

const video = document.querySelector(".player video");
const playButton = document.querySelector(".player button");

function showControls() {
  playButton.hidden = true;
  video.controls = true;
}

function playDemo(event) {
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  showControls();
  video.focus({ preventScroll: true });
  video.play().catch(() => {}); // Native controls remain available if playback is blocked.
}

video.addEventListener("play", showControls, { once: true });
playButton.addEventListener("click", playDemo);
document.querySelector(".watch").addEventListener("click", playDemo);
video.controls = false;
playButton.hidden = false;
