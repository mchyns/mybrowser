(() => {
  "use strict";

  const send = (payload) => {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  };

  const tabsContainer = document.getElementById("tabs-container");
  const bookmarksBar = document.getElementById("bookmarks-bar");
  const btnNewTab = document.getElementById("btn-new-tab");
  const btnBack = document.getElementById("btn-back");
  const btnForward = document.getElementById("btn-forward");
  const btnReload = document.getElementById("btn-reload");
  const iconReload = document.getElementById("icon-reload");
  const iconStop = document.getElementById("icon-stop");
  const omniboxForm = document.getElementById("omnibox-form");
  const omniboxInput = document.getElementById("omnibox-input");
  const siteBadge = document.getElementById("site-badge");
  const iconLock = document.getElementById("icon-lock");
  const iconWarn = document.getElementById("icon-warn");
  const iconInternal = document.getElementById("icon-internal");
  const btnBookmark = document.getElementById("btn-bookmark");
  const btnInstallWebstore = document.getElementById("btn-install-webstore");
  const btnShields = document.getElementById("btn-shields");
  const shieldCheck = document.getElementById("shield-check");
  const shieldsCount = document.getElementById("shields-count");
  const pinnedExtensions = document.getElementById("pinned-extensions");
  const btnExtensions = document.getElementById("btn-extensions");
  const btnDownloads = document.getElementById("btn-downloads");
  const downloadBadge = document.getElementById("download-badge");
  const btnMenu = document.getElementById("btn-menu");
  const loadBar = document.getElementById("load-bar");

  let activeState = null;
  let activePopover = "none";
  let isOmniboxEditing = false;
  let activeWebstoreExtId = null;
  let hoverCardTimer = null;
  let hoveredTabId = null;
  let lastTabsSig = "";
  let lastBmSig = "";
  let lastPinSig = "";

  const createTabSvg = (isPrivate) => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    if (isPrivate) {
      const path = document.createElementNS(ns, "path");
      path.setAttribute("d", "M2.5 9.5h11M4.5 9.5l1-4.5h5l1 4.5M5.5 11.8a1.4 1.4 0 1 0 0 .1M10.5 11.8a1.4 1.4 0 1 0 0 .1");
      path.setAttribute("fill", "none");
      path.setAttribute("stroke", "currentColor");
      path.setAttribute("stroke-width", "1.3");
      path.setAttribute("stroke-linecap", "round");
      svg.appendChild(path);
    } else {
      const circle = document.createElementNS(ns, "circle");
      circle.setAttribute("cx", "8");
      circle.setAttribute("cy", "8");
      circle.setAttribute("r", "5.3");
      circle.setAttribute("fill", "none");
      circle.setAttribute("stroke", "currentColor");
      circle.setAttribute("stroke-width", "1.3");
      svg.appendChild(circle);
      const line = document.createElementNS(ns, "path");
      line.setAttribute("d", "M2.8 8h10.4M8 2.7a7.8 7.8 0 0 1 0 10.6M8 2.7a7.8 7.8 0 0 0 0 10.6");
      line.setAttribute("fill", "none");
      line.setAttribute("stroke", "currentColor");
      line.setAttribute("stroke-width", "1.1");
      svg.appendChild(line);
    }
    return svg;
  };

  const createCloseSvg = () => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 12 12");
    svg.setAttribute("aria-hidden", "true");
    const path = document.createElementNS(ns, "path");
    path.setAttribute("d", "M3 3l6 6m0-6l-6 6");
    path.setAttribute("stroke", "currentColor");
    path.setAttribute("stroke-width", "1.4");
    path.setAttribute("stroke-linecap", "round");
    svg.appendChild(path);
    return svg;
  };

  const cancelAllHover = () => {
    if (hoverCardTimer) {
      clearTimeout(hoverCardTimer);
      hoverCardTimer = null;
    }
    if (hoveredTabId !== null) {
      const prev = hoveredTabId;
      hoveredTabId = null;
      send({ type: "unhover_tab", id: prev });
    }
  };

  const renderTabs = (tabs, activeId) => {
    const sig = JSON.stringify(
      tabs.map((t) => [
        t.id,
        t.title,
        t.loading,
        t.is_private,
        t.is_internal,
        t.favicon ? t.favicon.length : 0,
        t.id === activeId,
      ])
    );
    if (sig === lastTabsSig) return;
    lastTabsSig = sig;

    const frag = document.createDocumentFragment();
    for (const tab of tabs) {
      const el = document.createElement("div");
      el.className = "tab-item";
      if (tab.id === activeId) el.classList.add("active");
      if (tab.is_private) el.classList.add("private");
      el.setAttribute("role", "tab");
      el.setAttribute("tabindex", tab.id === activeId ? "0" : "-1");
      el.setAttribute("aria-selected", tab.id === activeId ? "true" : "false");

      const marker = document.createElement("span");
      marker.className = "tab-marker";
      if (tab.loading) {
        const sp = document.createElement("span");
        sp.className = "tab-spinner";
        marker.appendChild(sp);
      } else if (tab.is_internal) {
        const img = document.createElement("img");
        img.className = "tab-favicon";
        img.src = "logo.png";
        img.alt = "";
        marker.appendChild(img);
      } else if (tab.favicon && tab.favicon.startsWith("data:image/png;base64,")) {
        const img = document.createElement("img");
        img.className = "tab-favicon";
        img.src = tab.favicon;
        img.alt = "";
        marker.appendChild(img);
      } else {
        marker.appendChild(createTabSvg(tab.is_private));
      }

      const title = document.createElement("span");
      title.className = "tab-title";
      title.textContent = tab.title || (tab.is_private ? "Tab Privat" : "Tab Baru");

      const closeBtn = document.createElement("button");
      closeBtn.type = "button";
      closeBtn.className = "tab-close";
      closeBtn.title = "Tutup tab (Ctrl+W)";
      closeBtn.setAttribute("aria-label", `Tutup tab ${title.textContent}`);
      closeBtn.appendChild(createCloseSvg());
      // Never show the tab memory hover card when aiming at or clicking the close button.
      closeBtn.addEventListener("mouseenter", cancelAllHover);
      closeBtn.addEventListener("pointerenter", cancelAllHover);
      closeBtn.addEventListener("pointerdown", (ev) => {
        ev.stopPropagation();
        cancelAllHover();
      });
      closeBtn.addEventListener("mousedown", (ev) => {
        ev.stopPropagation();
        cancelAllHover();
      });
      closeBtn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        cancelAllHover();
        send({ type: "close_tab", id: tab.id });
      });

      el.addEventListener("mouseenter", (ev) => {
        if (ev.target instanceof Node && closeBtn.contains(ev.target)) return;
        if (activePopover !== "none" && activePopover !== "tabcard") return;
        if (hoverCardTimer) clearTimeout(hoverCardTimer);
        hoverCardTimer = setTimeout(() => {
          hoverCardTimer = null;
          if (!el.matches(":hover") || closeBtn.matches(":hover")) return;
          if (activePopover !== "none" && activePopover !== "tabcard") return;
          hoveredTabId = tab.id;
          const rect = el.getBoundingClientRect();
          send({
            type: "hover_tab",
            id: tab.id,
            anchor_x: rect.left,
            anchor_width: rect.width,
          });
        }, 520);
      });
      el.addEventListener("pointerout", (ev) => {
        if (!(ev.relatedTarget instanceof Node) || !el.contains(ev.relatedTarget)) {
          cancelAllHover();
        }
      });
      el.addEventListener("mousemove", (ev) => {
        if (ev.target instanceof Node && closeBtn.contains(ev.target)) {
          cancelAllHover();
        }
      });
      el.addEventListener("mouseleave", cancelAllHover);
      el.addEventListener("mousedown", cancelAllHover);

      el.addEventListener("click", () => {
        cancelAllHover();
        send({ type: "switch_tab", id: tab.id });
      });
      el.addEventListener("auxclick", (ev) => {
        if (ev.button === 1) {
          ev.preventDefault();
          cancelAllHover();
          send({ type: "close_tab", id: tab.id });
        }
      });
      el.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          send({ type: "switch_tab", id: tab.id });
        }
      });

      el.appendChild(marker);
      el.appendChild(title);
      el.appendChild(closeBtn);
      frag.appendChild(el);
    }
    tabsContainer.replaceChildren(frag);
  };

  const renderBookmarksBar = (items, showBar) => {
    bookmarksBar.classList.toggle("hidden", !showBar);
    if (!showBar) return;
    const sig = JSON.stringify(
      (Array.isArray(items) ? items : []).map((b) => [b.url, b.title, b.favicon ? b.favicon.length : 0])
    );
    if (sig === lastBmSig) return;
    lastBmSig = sig;

    const listWrap = document.createElement("div");
    listWrap.className = "bm-items";

    if (!Array.isArray(items) || items.length === 0) {
      const hint = document.createElement("span");
      hint.className = "bm-empty-hint";
      hint.textContent = "Tekan Ctrl+D untuk menambah bookmark cepat.";
      listWrap.appendChild(hint);
    } else {
      for (const bm of items) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "bm-chip";
        btn.title = `${bm.title}\n${bm.url}`;

        if (bm.favicon && bm.favicon.startsWith("data:image/png;base64,")) {
          const img = document.createElement("img");
          img.className = "bm-chip-icon";
          img.src = bm.favicon;
          img.alt = "";
          btn.appendChild(img);
        } else {
          const svg = createTabSvg(false);
          svg.classList.add("bm-chip-fallback");
          btn.appendChild(svg);
        }

        const label = document.createElement("span");
        label.className = "bm-chip-label";
        label.textContent = bm.title;
        btn.appendChild(label);

        btn.addEventListener("click", () => send({ type: "navigate", input: bm.url }));
        btn.addEventListener("auxclick", (ev) => {
          if (ev.button === 1) {
            ev.preventDefault();
            send({ type: "navigate", input: bm.url, new_tab: true });
          }
        });
        listWrap.appendChild(btn);
      }
    }

    const closeBar = document.createElement("button");
    closeBar.type = "button";
    closeBar.className = "bm-close-btn";
    closeBar.title = "Sembunyikan bilah bookmark (Ctrl+Shift+B)";
    closeBar.setAttribute("aria-label", "Sembunyikan bilah bookmark");
    closeBar.appendChild(createCloseSvg());
    closeBar.addEventListener("click", () => send({ type: "toggle_bookmarks_bar" }));

    bookmarksBar.replaceChildren(listWrap, closeBar);
  };

  const renderPinnedExtensions = (items) => {
    if (!pinnedExtensions) return;
    const list = Array.isArray(items) ? items : [];
    const sig = JSON.stringify(list.map((e) => [e.id, e.name, e.enabled, e.icon ? e.icon.length : 0]));
    if (sig === lastPinSig) return;
    lastPinSig = sig;
    const frag = document.createDocumentFragment();
    for (const ext of list) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `pinned-ext-btn${ext.enabled ? "" : " is-disabled"}`;
      btn.title = ext.enabled ? ext.name : `${ext.name} (Nonaktif)`;
      btn.setAttribute("aria-label", ext.name);
      if (ext.icon && ext.icon.startsWith("data:image/")) {
        const img = document.createElement("img");
        img.src = ext.icon;
        img.alt = "";
        btn.appendChild(img);
      } else {
        const ns = "http://www.w3.org/2000/svg";
        const svg = document.createElementNS(ns, "svg");
        svg.setAttribute("viewBox", "0 0 24 24");
        svg.setAttribute("aria-hidden", "true");
        const path = document.createElementNS(ns, "path");
        path.setAttribute(
          "d",
          "M10.5 4a2 2 0 1 1 4 0v1h3a1 1 0 0 1 1 1v3h1a2 2 0 1 1 0 4h-1v3a1 1 0 0 1-1 1h-3v1a2 2 0 1 1-4 0v-1h-3a1 1 0 0 1-1-1v-3h-1a2 2 0 1 1 0-4h1V6a1 1 0 0 1 1-1h3V4z"
        );
        path.setAttribute("fill", "none");
        path.setAttribute("stroke", "currentColor");
        path.setAttribute("stroke-width", "1.7");
        path.setAttribute("stroke-linejoin", "round");
        svg.appendChild(path);
        btn.appendChild(svg);
      }
      btn.addEventListener("click", () => {
        const rect = btn.getBoundingClientRect();
        send({
          type: "open_extension_action",
          id: ext.id,
          anchor_x: rect.left,
          anchor_width: rect.width,
        });
      });
      frag.appendChild(btn);
    }
    pinnedExtensions.replaceChildren(frag);
  };

  window.__aegisSync = (snapshot) => {
    if (!snapshot) return;
    document.documentElement.dataset.theme = snapshot.theme_resolved || "light";
    activePopover = snapshot.popover || "none";

    btnShields.setAttribute("aria-expanded", String(activePopover === "shields"));
    if (btnExtensions) {
      btnExtensions.setAttribute("aria-expanded", String(activePopover === "extensions"));
    }
    btnDownloads.setAttribute("aria-expanded", String(activePopover === "downloads"));
    btnMenu.setAttribute("aria-expanded", String(activePopover === "menu"));
    renderPinnedExtensions(snapshot.pinned_extensions || []);

    const dlCount = snapshot.active_downloads || 0;
    downloadBadge.textContent = String(dlCount);
    downloadBadge.classList.toggle("hidden", dlCount === 0);

    const active = snapshot.active_tab;
    activeState = active;
    renderTabs(snapshot.tabs || [], active ? active.id : -1);
    renderBookmarksBar(snapshot.bookmarks_bar || [], Boolean(snapshot.show_bookmarks_bar));

    if (!active) return;

    btnBack.disabled = !active.can_go_back;
    btnForward.disabled = !active.can_go_forward;

    iconReload.classList.toggle("hidden", active.loading);
    iconStop.classList.toggle("hidden", !active.loading);
    btnReload.title = active.loading ? "Hentikan pemuatan (Esc)" : "Muat ulang (Ctrl+R)";
    btnReload.setAttribute("aria-label", active.loading ? "Hentikan" : "Muat ulang");
    loadBar.classList.toggle("loading", active.loading);

    if (!isOmniboxEditing) {
      const nextVal = active.display_url === "mybrowser://newtab" ? "" : active.display_url;
      omniboxInput.value = nextVal;
    }

    siteBadge.classList.toggle("insecure", active.is_http && !active.is_internal);
    siteBadge.classList.toggle("internal", active.is_internal);
    iconLock.classList.toggle("hidden", !active.is_https || active.is_internal);
    iconWarn.classList.toggle("hidden", !(active.is_http && !active.is_internal));
    iconInternal.classList.toggle("hidden", !active.is_internal);
    siteBadge.title = active.is_internal
      ? "Halaman internal MyBrowser"
      : active.is_https
      ? "Koneksi aman (HTTPS)"
      : "Koneksi tidak terenkripsi (HTTP)";

    btnBookmark.classList.toggle("bookmarked", active.is_bookmarked);
    btnBookmark.setAttribute("aria-pressed", String(active.is_bookmarked));
    btnBookmark.disabled = active.is_internal;

    activeWebstoreExtId = active.webstore_ext_id || null;
    if (btnInstallWebstore) {
      btnInstallWebstore.classList.toggle("hidden", !activeWebstoreExtId);
      const busy = Boolean(snapshot.extension_busy);
      btnInstallWebstore.disabled = busy;
      const labelEl = btnInstallWebstore.querySelector("span");
      if (labelEl) labelEl.textContent = busy ? "Memasang..." : "Pasang";
    }

    const shieldsOn = active.shields_enabled && !active.is_internal;
    btnShields.classList.toggle("off", !active.shields_enabled);
    shieldCheck.classList.toggle("hidden", !active.shields_enabled);
    shieldsCount.textContent = active.is_internal ? "0" : String(active.blocked_count || 0);
    btnShields.title = shieldsOn
      ? `Shields aktif (${active.blocked_count} diblokir di tab ini)`
      : active.is_internal
      ? "Shields (nonaktif pada halaman internal)"
      : "Shields dimatikan untuk situs ini";
  };

  window.__aegisShieldsCount = (count) => {
    shieldsCount.textContent = String(count || 0);
  };

  window.__aegisFocusOmnibox = () => {
    omniboxInput.focus();
    omniboxInput.select();
  };

  btnNewTab.addEventListener("click", () => send({ type: "new_tab" }));
  btnBack.addEventListener("click", () => send({ type: "back" }));
  btnForward.addEventListener("click", () => send({ type: "forward" }));
  btnReload.addEventListener("click", () => {
    if (activeState && activeState.loading) {
      send({ type: "stop" });
    } else {
      send({ type: "reload" });
    }
  });
  btnBookmark.addEventListener("click", () => send({ type: "toggle_bookmark" }));
  if (btnInstallWebstore) {
    btnInstallWebstore.addEventListener("click", () => {
      if (activeWebstoreExtId) {
        send({ type: "install_extension_from_store", input: activeWebstoreExtId });
      }
    });
  }

  const togglePopover = (kind, anchorEl) => {
    if (activePopover === kind) {
      send({ type: "hide_popover" });
      return;
    }
    const rect = anchorEl.getBoundingClientRect();
    send({
      type: "show_popover",
      kind,
      anchor_x: rect.left,
      anchor_width: rect.width,
    });
  };

  btnShields.addEventListener("click", () => togglePopover("shields", btnShields));
  if (btnExtensions) {
    btnExtensions.addEventListener("click", () => togglePopover("extensions", btnExtensions));
  }
  btnDownloads.addEventListener("click", () => togglePopover("downloads", btnDownloads));
  btnMenu.addEventListener("click", () => togglePopover("menu", btnMenu));

  // Dismiss any open popover when clicking elsewhere on the tab strip or toolbar.
  document.addEventListener(
    "pointerdown",
    (ev) => {
      if (activePopover === "none") return;
      const target = ev.target;
      if (
        target instanceof Node &&
        (btnShields.contains(target) ||
          (btnExtensions && btnExtensions.contains(target)) ||
          (pinnedExtensions && pinnedExtensions.contains(target)) ||
          btnDownloads.contains(target) ||
          btnMenu.contains(target) ||
          omniboxInput.contains(target))
      ) {
        return;
      }
      send({ type: "hide_popover" });
    },
    true
  );

  omniboxForm.addEventListener("submit", (ev) => {
    ev.preventDefault();
    isOmniboxEditing = false;
    const value = omniboxInput.value;
    send({ type: "hide_popover" });
    send({ type: "navigate", input: value });
    omniboxInput.blur();
  });

  omniboxInput.addEventListener("focus", () => {
    isOmniboxEditing = true;
    omniboxInput.select();
    const rect = omniboxForm.getBoundingClientRect();
    send({
      type: "show_popover",
      kind: "omnibox",
      query: omniboxInput.value,
      anchor_x: rect.left,
      anchor_width: rect.width,
    });
  });

  omniboxInput.addEventListener("input", () => {
    const rect = omniboxForm.getBoundingClientRect();
    send({
      type: "show_popover",
      kind: "omnibox",
      query: omniboxInput.value,
      anchor_x: rect.left,
      anchor_width: rect.width,
    });
  });

  omniboxInput.addEventListener("blur", () => {
    setTimeout(() => {
      isOmniboxEditing = false;
      if (activeState) {
        omniboxInput.value =
          activeState.display_url === "mybrowser://newtab" ? "" : activeState.display_url;
      }
      if (activePopover === "omnibox") {
        send({ type: "hide_popover" });
      }
    }, 160);
  });

  omniboxInput.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      isOmniboxEditing = false;
      send({ type: "hide_popover" });
      omniboxInput.blur();
    }
  });

  document.addEventListener("keydown", (ev) => {
    const key = ev.key.toLowerCase();
    if (ev.key === "F5") {
      ev.preventDefault();
      send({ type: "reload" });
    } else if (ev.key === "F11") {
      ev.preventDefault();
      send({ type: "toggle_fullscreen" });
    } else if (ev.key === "F12") {
      ev.preventDefault();
      send({ type: "toggle_dev_tools" });
    } else if (ev.altKey && !ev.ctrlKey && !ev.shiftKey) {
      if (ev.key === "ArrowLeft") {
        ev.preventDefault();
        send({ type: "back" });
      } else if (ev.key === "ArrowRight") {
        ev.preventDefault();
        send({ type: "forward" });
      }
    } else if (ev.ctrlKey && !ev.altKey) {
      if (ev.shiftKey && key === "t") {
        ev.preventDefault();
        send({ type: "reopen_closed_tab" });
      } else if (ev.shiftKey && key === "n") {
        ev.preventDefault();
        send({ type: "new_tab", private: true });
      } else if (ev.shiftKey && key === "b") {
        ev.preventDefault();
        send({ type: "toggle_bookmarks_bar" });
      } else if (!ev.shiftKey && key === "t") {
        ev.preventDefault();
        send({ type: "new_tab" });
      } else if (!ev.shiftKey && key === "w" && activeState) {
        ev.preventDefault();
        send({ type: "close_tab", id: activeState.id });
      } else if (!ev.shiftKey && key === "l") {
        ev.preventDefault();
        omniboxInput.focus();
        omniboxInput.select();
      } else if (!ev.shiftKey && key === "r") {
        ev.preventDefault();
        send({ type: "reload" });
      } else if (!ev.shiftKey && key === "d") {
        ev.preventDefault();
        send({ type: "toggle_bookmark" });
      } else if (!ev.shiftKey && key === "h") {
        ev.preventDefault();
        send({ type: "open_internal", page: "history", new_tab: true });
      } else if (!ev.shiftKey && key === "j") {
        ev.preventDefault();
        send({ type: "open_internal", page: "downloads", new_tab: true });
      } else if (!ev.shiftKey && (ev.key === "+" || ev.key === "=")) {
        ev.preventDefault();
        send({ type: "zoom_in" });
      } else if (!ev.shiftKey && ev.key === "-") {
        ev.preventDefault();
        send({ type: "zoom_out" });
      } else if (!ev.shiftKey && ev.key === "0") {
        ev.preventDefault();
        send({ type: "zoom_reset" });
      }
    }
  });

  document.addEventListener("mouseleave", cancelAllHover);
  document.addEventListener("pointerleave", cancelAllHover);
  window.addEventListener("blur", cancelAllHover);
  document.addEventListener("wheel", cancelAllHover, { passive: true });
  document.addEventListener("keydown", cancelAllHover);

  send({ type: "chrome_ready" });
})();
