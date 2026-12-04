/*
 * Pece boot glue.
 * Static semantic HTML + precision CSS paint immediately (including the splash),
 * while the Rust/WASM module below owns every gesture, transition, and haptic.
 */
const params = new URLSearchParams(window.location.search);

if (params.has("preview")) {
  document.documentElement.classList.add("preview");
}
if (params.has("freeze")) {
  document.documentElement.classList.add("freeze");
}
if (params.has("nosplash")) {
  document.documentElement.classList.add("no-splash");
  const splash = document.getElementById("pece-splash");
  if (splash) splash.setAttribute("hidden", "");
}

/* Put the correct sheet on screen before the WASM payload lands. */
const knownScreens = ["wallet", "activity", "profile", "ai"];
const requested = window.location.hash.replace(/^#/, "");
const initial = knownScreens.includes(requested) ? requested : "wallet";

document.body.dataset.screen = initial;
document.querySelectorAll(".screen").forEach((screen) => {
  const active = screen.dataset.screen === initial;
  screen.classList.toggle("is-active", active);
  screen.setAttribute("aria-hidden", String(!active));
});
document.querySelectorAll("[data-tab]").forEach((item) => {
  const active = item.dataset.tab === initial;
  item.classList.toggle("is-active", active);
  if (active) item.setAttribute("aria-current", "page");
  else item.removeAttribute("aria-current");
});

window.__PECE_BOOT_TS = performance.now();

requestAnimationFrame(() => {
  requestAnimationFrame(() => {
    window.__TAURI_INTERNALS__?.invoke?.("dismiss_native_splash").catch?.(() => {});
  });
});

import("./wasm/kacx.js")
  .then(({ default: init, start }) => init().then(start))
  .catch((error) => {
    console.error("Pece failed to initialise", error);
    document.documentElement.classList.add("wasm-failed");
  });
