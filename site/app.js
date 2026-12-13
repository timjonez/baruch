(() => {
  const root = document.documentElement;
  const themeBtn = document.getElementById("theme-toggle");

  function getPreferredTheme() {
    const stored = localStorage.getItem("baruch-theme");
    if (stored === "light" || stored === "dark") return stored;
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }

  function applyTheme(theme) {
    root.setAttribute("data-theme", theme);
    if (themeBtn) {
      themeBtn.setAttribute(
        "aria-label",
        theme === "dark" ? "Switch to light theme" : "Switch to dark theme"
      );
    }
  }

  applyTheme(getPreferredTheme());

  if (themeBtn) {
    themeBtn.addEventListener("click", () => {
      const next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
      localStorage.setItem("baruch-theme", next);
      applyTheme(next);
    });
  }

  function initTablist(tabSelector, panelSelector, dataAttr) {
    const tabs = Array.from(document.querySelectorAll(tabSelector));
    const panels = Array.from(document.querySelectorAll(panelSelector));
    if (!tabs.length || !panels.length) return () => {};

    function activate(key, focusTab = false) {
      tabs.forEach((tab) => {
        const match = tab.dataset[dataAttr] === key;
        tab.classList.toggle("is-active", match);
        tab.setAttribute("aria-selected", String(match));
        tab.tabIndex = match ? 0 : -1;
        if (match && focusTab) tab.focus();
      });

      panels.forEach((panel) => {
        const match = panel.dataset.osPanel === key;
        panel.classList.toggle("is-active", match);
        panel.hidden = !match;
      });
    }

    tabs.forEach((tab, index) => {
      tab.addEventListener("click", () => activate(tab.dataset[dataAttr]));
      tab.addEventListener("keydown", (e) => {
        let nextIndex = null;
        if (e.key === "ArrowRight") nextIndex = (index + 1) % tabs.length;
        else if (e.key === "ArrowLeft") nextIndex = (index - 1 + tabs.length) % tabs.length;
        else if (e.key === "Home") nextIndex = 0;
        else if (e.key === "End") nextIndex = tabs.length - 1;

        if (nextIndex !== null) {
          e.preventDefault();
          activate(tabs[nextIndex].dataset[dataAttr], true);
        }
      });
    });

    return activate;
  }

  const activateOs = initTablist(".os-tab", ".os-panel", "os");

  // Copy buttons in install instructions
  document.querySelectorAll(".copy-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const text = btn.dataset.copy;
      if (!text || !navigator.clipboard) return;
      navigator.clipboard.writeText(text).then(() => {
        const orig = btn.textContent;
        btn.textContent = "Copied";
        setTimeout(() => {
          btn.textContent = orig;
        }, 1500);
      });
    });
  });

  // Lightbox for 3x2 feature screenshots
  const lightbox = document.getElementById("lightbox");
  const lightboxImg = document.getElementById("lightbox-img");
  const lightboxClose = document.getElementById("lightbox-close");

  if (lightbox && lightboxImg) {
    document.querySelectorAll("[data-lightbox-src]").forEach((btn) => {
      btn.addEventListener("click", () => {
        lightboxImg.src = btn.dataset.lightboxSrc;
        lightboxImg.alt = btn.dataset.lightboxAlt || "";
        lightbox.showModal();
      });
    });

    if (lightboxClose) {
      lightboxClose.addEventListener("click", () => lightbox.close());
    }

    lightbox.addEventListener("click", (e) => {
      if (e.target === lightbox) lightbox.close();
    });
  }

  // Auto-select visitor's OS tab when obvious
  const ua = (navigator.userAgent || "").toLowerCase();
  if (ua.includes("win")) activateOs("windows");
  else if (ua.includes("mac")) activateOs("macos");
  else if (ua.includes("arch")) activateOs("arch");
  else if (ua.includes("linux")) activateOs("debian");

  // Enhance download links with latest GitHub Release metadata if reachable
  fetch("https://api.github.com/repos/timjonez/baruch/releases/latest")
    .then((res) => (res.ok ? res.json() : null))
    .then((release) => {
      if (!release || !release.tag_name) return;

      const versionBadge = document.getElementById("version-badge");
      const versionLabel = document.getElementById("download-version-label");
      if (versionBadge) versionBadge.textContent = release.tag_name;
      if (versionLabel) versionLabel.textContent = release.tag_name;

      const assets = Array.isArray(release.assets) ? release.assets : [];
      const matchers = [
        ["dl-macos", (name) => name.endsWith(".dmg")],
        ["dl-windows", (name) => name.endsWith("-setup.exe")],
        ["dl-debian", (name) => name.endsWith(".deb")],
        ["dl-arch", (name) => name.endsWith(".pkg.tar.zst")],
      ];

      matchers.forEach(([id, predicate]) => {
        const asset = assets.find((a) => predicate(a.name || ""));
        const el = document.getElementById(id);
        if (asset && el && asset.browser_download_url) {
          el.href = asset.browser_download_url;
        }
      });
    })
    .catch(() => {
      // Keep static fallback links to /releases/latest
    });
})();
