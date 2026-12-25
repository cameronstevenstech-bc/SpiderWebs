// Light or dark: follows the computer, unless the person has chosen one.
(() => {
  const system = matchMedia("(prefers-color-scheme: dark)");
  let chosen = "auto";
  try { chosen = localStorage.getItem("theme") || "auto"; } catch { /* no storage: follow the computer */ }
  const apply = () => (document.documentElement.dataset.theme = chosen === "auto" ? (system.matches ? "dark" : "light") : chosen);
  system.addEventListener("change", apply);
  window.swTheme = {
    choice: () => (["light", "dark"].includes(chosen) ? chosen : "auto"),
    choose: (t) => { chosen = t; try { localStorage.setItem("theme", t); } catch { /* lasts until closed */ } apply(); },
  };
  apply();
})();
