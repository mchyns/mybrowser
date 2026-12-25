(() => {
  "use strict";

  const send = (payload) => {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  };

  const sitesContainer = document.getElementById("sidebar-sites");
  const addBtn = document.getElementById("btn-sidebar-add");
  const readingBtn = document.getElementById("btn-sidebar-reading");
  const notesBtn = document.getElementById("btn-sidebar-notes");

  let lastSitesSig = "";

  document.querySelectorAll("[data-open-page]").forEach((btn) => {
    btn.addEventListener("click", () => {
      send({ type: "open_internal", page: btn.dataset.openPage, new_tab: true });
    });
  });

  if (readingBtn) {
    readingBtn.addEventListener("click", () => {
      const rect = readingBtn.getBoundingClientRect();
      send({ type: "show_sidebar_panel", kind: "readinglist", anchor_y: rect.top });
    });
  }
  if (notesBtn) {
    notesBtn.addEventListener("click", () => {
      const rect = notesBtn.getBoundingClientRect();
      send({ type: "show_sidebar_panel", kind: "notes", anchor_y: rect.top });
    });
  }

  if (addBtn) {
    addBtn.addEventListener("click", () => {
      const rect = addBtn.getBoundingClientRect();
      send({ type: "show_sidebar_add", anchor_y: rect.top });
    });
  }

  window.__aegisSidebar = (payload) => {
    if (!payload) return;
    document.documentElement.dataset.theme = payload.theme_resolved || "light";
    if (!sitesContainer) return;

    const items = Array.isArray(payload.items) ? payload.items : [];
    const activeHost = (payload.active_host || "").toLowerCase();
    const sig = JSON.stringify(
      items.map((it) => [it.url, it.title, it.favicon ? it.favicon.length : 0, activeHost])
    );
    if (sig === lastSitesSig) return;
    lastSitesSig = sig;

    const frag = document.createDocumentFragment();
    for (const item of items) {
      const btn = document.createElement("button");
      btn.type = "button";
      let itemHost = "";
      try {
        itemHost = new URL(item.url).hostname.toLowerCase();
      } catch {
        itemHost = "";
      }
      const isCurrent = Boolean(activeHost && itemHost && activeHost === itemHost);
      btn.className = `side-btn side-site-btn${isCurrent ? " active" : ""}`;
      btn.title = `${item.title || itemHost || item.url}\n(Klik kanan untuk hapus)`;
      btn.setAttribute("aria-label", item.title || item.url);

      if (item.favicon && item.favicon.startsWith("data:image/png;base64,")) {
        const img = document.createElement("img");
        img.src = item.favicon;
        img.alt = "";
        btn.appendChild(img);
      } else {
        btn.textContent = (item.title || itemHost || "?").charAt(0).toUpperCase();
      }

      btn.addEventListener("click", () => {
        send({ type: "navigate", input: item.url, new_tab: true });
      });
      btn.addEventListener("contextmenu", (ev) => {
        ev.preventDefault();
        send({ type: "remove_sidebar_item", url: item.url });
      });
      btn.addEventListener("auxclick", (ev) => {
        if (ev.button === 1) {
          ev.preventDefault();
          send({ type: "remove_sidebar_item", url: item.url });
        }
      });

      frag.appendChild(btn);
    }
    sitesContainer.replaceChildren(frag);
  };

  send({ type: "sidebar_ready" });
})();
