const root = document.querySelector<HTMLElement>(".journey")!;
const slides = [...root.querySelectorAll<HTMLElement>(".scene")];
const jumps = [...root.querySelectorAll<HTMLButtonElement>(".jump")];
const toggle = root.querySelector<HTMLButtonElement>(".toggle")!;
const motion = matchMedia("(prefers-reduced-motion: reduce)");
let playing = !motion.matches;
let visible = false;
let current = 0;
let elapsed = 0;
let started = 0;
let timer: number | undefined;
const duration = 5200;

function sync() {
  const run = playing && visible && !document.hidden;
  if (timer !== undefined) {
    clearTimeout(timer);
    timer = undefined;
    elapsed += performance.now() - started;
  }
  root.dataset.paused = String(!run);
  toggle.setAttribute("aria-label", playing ? "Pause demo" : "Play demo");
  if (run) {
    started = performance.now();
    timer = window.setTimeout(() => show((current + 1) % slides.length), duration - elapsed);
  }
}

function show(index: number) {
  clearTimeout(timer);
  timer = undefined;
  elapsed = 0;
  root.dataset.selected = String(!playing);
  slides[current].hidden = true;
  jumps[current].setAttribute("aria-pressed", "false");
  current = index;
  slides[current].hidden = false;
  jumps[current].setAttribute("aria-pressed", "true");
  root.querySelector("output")!.textContent = (index + 1) + " / " + slides.length;
  sync();
}

root.querySelector<HTMLElement>(".controls")!.hidden = false;
toggle.onclick = () => {
  playing = !playing;
  if (playing) root.dataset.selected = "false";
  sync();
};
jumps.forEach((button, index) => {
  button.onclick = () => { playing = false; show(index); };
});
motion.onchange = () => { playing = !motion.matches; sync(); };
document.addEventListener("visibilitychange", sync);
new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  sync();
}, { threshold: 0.25 }).observe(root);
sync();

