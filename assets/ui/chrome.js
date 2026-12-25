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
  const btnTabSearch = document.getElementById("btn-tab-search");
  const btnVtabsToggle = document.getElementById("btn-vtabs-toggle");
  const btnMedia = document.getElementById("btn-media");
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
  const btnPip = document.getElementById("btn-pip");
  const btnShields = document.getElementById("btn-shields");
  const shieldCheck = document.getElementById("shield-check");
  const shieldsCount = document.getElementById("shields-count");
  const pinnedExtensions = document.getElementById("pinned-extensions");
  const btnExtensions = document.getElementById("btn-extensions");
  const btnDownloads = document.getElementById("btn-downloads");
  const downloadBadge = document.getElementById("download-badge");
  const downloadDoneDot = document.getElementById("download-done-dot");
  const btnProfile = document.getElementById("btn-profile");
  const profileAvatarLetter = document.getElementById("profile-avatar-letter");
  const btnMenu = document.getElementById("btn-menu");
  const menuUpdateDot = document.getElementById("menu-update-dot");
  const loadBar = document.getElementById("load-bar");

  let activeState = null;
  let lastActiveTabId = null;
  let activePopover = "none";
  let isOmniboxEditing = false;
  let suppressOmniboxPopoverOnce = false;
  let activeWebstoreExtId = null;
  let otherWindowOpen = false;
  let hoverCardTimer = null;
  let hoveredTabId = null;
  let dragState = null;
  let suppressTabClickId = null;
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

  const createSpeakerSvg = (muted) => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    const body = document.createElementNS(ns, "path");
    body.setAttribute("d", "M2.5 6h2.4l3-2.6v9.2l-3-2.6H2.5z");
    body.setAttribute("fill", "none");
    body.setAttribute("stroke", "currentColor");
    body.setAttribute("stroke-width", "1.3");
    body.setAttribute("stroke-linejoin", "round");
    svg.appendChild(body);
    const wave = document.createElementNS(ns, "path");
    wave.setAttribute(
      "d",
      muted ? "M10.4 6.2l3.2 3.6m0-3.6l-3.2 3.6" : "M10.5 5.4a3.5 3.5 0 0 1 0 5.2M12.2 3.8a5.8 5.8 0 0 1 0 8.4"
    );
    wave.setAttribute("fill", "none");
    wave.setAttribute("stroke", "currentColor");
    wave.setAttribute("stroke-width", "1.3");
    wave.setAttribute("stroke-linecap", "round");
    svg.appendChild(wave);
    return svg;
  };

  const renderTabs = (tabs, activeId, groups, splitSecondaryId) => {
    const groupMap = new Map((groups || []).map((g) => [g.id, g]));
    const groupCounts = new Map();
    for (const t of tabs) {
      if (t.group_id) {
        groupCounts.set(t.group_id, (groupCounts.get(t.group_id) || 0) + 1);
      }
    }
    const sig = JSON.stringify([
      tabs.map((t) => [
        t.id,
        t.title,
        t.loading,
        t.is_private,
        t.is_internal,
        t.pinned,
        t.playing_audio,
        t.muted,
        t.sleeping,
        t.group_id,
        t.favicon ? t.favicon.length : 0,
        t.id === activeId,
        t.id === splitSecondaryId,
      ]),
      (groups || []).map((g) => [g.id, g.name, g.color, g.collapsed]),
    ]);
    if (sig === lastTabsSig) return;
    lastTabsSig = sig;

    const frag = document.createDocumentFragment();
    const emittedGroups = new Set();
    for (const tab of tabs) {
      const grp = tab.group_id ? groupMap.get(tab.group_id) : null;
      if (grp && !emittedGroups.has(grp.id)) {
        emittedGroups.add(grp.id);
        const pill = document.createElement("button");
        pill.type = "button";
        pill.className = `tab-group-pill color-${grp.color || "blue"}`;
        pill.textContent = grp.name;
        pill.title = grp.collapsed ? `Buka grup ${grp.name}` : `Lipat grup ${grp.name}`;
        pill.addEventListener("click", () => {
          send({ type: "toggle_group_collapse", group_id: grp.id });
        });
        frag.appendChild(pill);
      }
      if (grp && grp.collapsed && tab.id !== activeId && tab.id !== splitSecondaryId) {
        continue;
      }

      const el = document.createElement("div");
      el.className = "tab-item";
      if (tab.id === activeId) el.classList.add("active");
      if (tab.is_private) el.classList.add("private");
      if (tab.pinned) el.classList.add("is-pinned");
      if (grp && (groupCounts.get(grp.id) || 0) > 3 && !tab.pinned) {
        el.classList.add("is-group-compact");
      }
      if (tab.sleeping) el.classList.add("is-sleeping");
      if (tab.id === splitSecondaryId) el.classList.add("is-split-secondary");
      if (grp) el.classList.add(`group-${grp.color || "blue"}`);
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

      el.addEventListener("contextmenu", (ev) => {
        ev.preventDefault();
        cancelAllHover();
        const rect = el.getBoundingClientRect();
        send({
          type: "show_tab_menu",
          id: tab.id,
          anchor_x: rect.left,
          anchor_width: rect.width,
        });
      });

      el.addEventListener("pointerdown", (ev) => {
        if (ev.button !== 0) return;
        if (
          ev.target instanceof Node &&
          (closeBtn.contains(ev.target) || ev.target.closest(".tab-audio-btn"))
        ) {
          return;
        }
        cancelAllHover();
        dragState = {
          id: tab.id,
          el,
          startX: ev.clientX,
          startY: ev.clientY,
          dragging: false,
          tearingOff: false,
          dropTargetIdx: null,
          pointerId: ev.pointerId,
        };
        try {
          el.setPointerCapture(ev.pointerId);
        } catch {}
      });

      el.addEventListener("pointermove", (ev) => {
        if (!dragState || dragState.id !== tab.id || dragState.pointerId !== ev.pointerId) return;
        const dx = ev.clientX - dragState.startX;
        const dy = ev.clientY - dragState.startY;
        if (!dragState.dragging && (Math.abs(dx) > 6 || Math.abs(dy) > 6)) {
          dragState.dragging = true;
          el.classList.add("is-dragging");
        }
        if (!dragState.dragging) return;

        const clearIndicators = () => {
          tabsContainer.querySelectorAll(".drop-before, .drop-after").forEach((node) => {
            node.classList.remove("drop-before", "drop-after");
          });
        };

        if ((dy > 48 || dy < -20) && (tabs.length > 1 || otherWindowOpen)) {
          dragState.tearingOff = true;
          dragState.dropTargetIdx = null;
          clearIndicators();
          el.classList.add("is-tearing-off");
          return;
        }
        dragState.tearingOff = false;
        el.classList.remove("is-tearing-off");
        clearIndicators();

        const tabEls = Array.from(tabsContainer.querySelectorAll(".tab-item"));
        let targetIdx = null;
        for (let i = 0; i < tabEls.length; i++) {
          const node = tabEls[i];
          const r = node.getBoundingClientRect();
          if (ev.clientX >= r.left && ev.clientX <= r.right) {
            const after = ev.clientX > r.left + r.width / 2;
            node.classList.add(after ? "drop-after" : "drop-before");
            const nodeId = Number(node.dataset.tabId);
            const realIdx = tabs.findIndex((t) => t.id === nodeId);
            const fromIdx = tabs.findIndex((t) => t.id === tab.id);
            if (realIdx >= 0 && fromIdx >= 0) {
              let dest = after ? realIdx + 1 : realIdx;
              if (fromIdx < dest) dest -= 1;
              targetIdx = dest;
            }
            break;
          }
        }
        dragState.dropTargetIdx = targetIdx;
      });

      const finishDrag = (ev) => {
        if (!dragState || dragState.id !== tab.id || dragState.pointerId !== ev.pointerId) return;
        const st = dragState;
        dragState = null;
        try {
          el.releasePointerCapture(ev.pointerId);
        } catch {}
        el.classList.remove("is-dragging", "is-tearing-off");
        tabsContainer.querySelectorAll(".drop-before, .drop-after").forEach((node) => {
          node.classList.remove("drop-before", "drop-after");
        });
        if (!st.dragging) return;

        suppressTabClickId = tab.id;
        if (st.tearingOff && (tabs.length > 1 || otherWindowOpen)) {
          send({
            type: "detach_tab",
            id: tab.id,
            screen_x: ev.screenX,
            screen_y: ev.screenY,
          });
        } else if (st.dropTargetIdx !== null) {
          send({ type: "move_tab", id: tab.id, to_index: st.dropTargetIdx });
        }
      };

      el.addEventListener("pointerup", finishDrag);
      el.addEventListener("pointercancel", finishDrag);
      el.dataset.tabId = String(tab.id);

      el.addEventListener("click", () => {
        if (suppressTabClickId === tab.id) {
          suppressTabClickId = null;
          return;
        }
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
      if (!tab.pinned && (tab.playing_audio || tab.muted)) {
        const audioBtn = document.createElement("button");
        audioBtn.type = "button";
        audioBtn.className = `tab-audio-btn${tab.muted ? " is-muted" : ""}`;
        audioBtn.title = tab.muted ? "Aktifkan suara tab" : "Bisukan tab";
        audioBtn.setAttribute("aria-label", tab.muted ? "Aktifkan suara tab" : "Bisukan tab");
        audioBtn.appendChild(createSpeakerSvg(Boolean(tab.muted)));
        audioBtn.addEventListener("pointerdown", (ev) => {
          ev.stopPropagation();
          cancelAllHover();
        });
        audioBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          cancelAllHover();
          send({ type: "toggle_mute_tab", id: tab.id });
        });
        el.appendChild(audioBtn);
      }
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
    document.body.classList.toggle("vertical-tabs", Boolean(snapshot.vertical_tabs));
    activePopover = snapshot.popover || "none";
    if (btnVtabsToggle) {
      btnVtabsToggle.setAttribute("aria-pressed", String(Boolean(snapshot.vertical_tabs)));
    }
    if (btnMedia) {
      const mCount = snapshot.media_active_count || 0;
      btnMedia.classList.toggle("hidden", mCount === 0);
      btnMedia.classList.toggle("is-playing", Boolean(snapshot.media_playing));
      btnMedia.setAttribute("aria-expanded", String(activePopover === "media"));
    }

    btnShields.setAttribute("aria-expanded", String(activePopover === "shields"));
    if (btnExtensions) {
      btnExtensions.setAttribute("aria-expanded", String(activePopover === "extensions"));
    }
    btnDownloads.setAttribute("aria-expanded", String(activePopover === "downloads"));
    if (btnProfile) {
      btnProfile.setAttribute("aria-expanded", String(activePopover === "profiles"));
      if (snapshot.active_profile && snapshot.active_profile.name) {
        const pname = snapshot.active_profile.name;
        const pcolor = snapshot.active_profile.color || "blue";
        btnProfile.className = `profile-avatar-btn color-${pcolor}`;
        btnProfile.title = snapshot.active_profile.email
          ? `${pname} (${snapshot.active_profile.email})`
          : `Profil: ${pname}`;
        btnProfile.setAttribute("aria-label", `Profil ${pname}`);
        const av = snapshot.active_profile.avatar;
        if (av && av.startsWith("data:image/")) {
          const img = document.createElement("img");
          img.src = av;
          img.alt = "";
          btnProfile.replaceChildren(img);
        } else if (profileAvatarLetter) {
          profileAvatarLetter.textContent = pname.trim().charAt(0).toUpperCase() || "D";
          btnProfile.replaceChildren(profileAvatarLetter);
        }
      }
    }
    btnMenu.setAttribute("aria-expanded", String(activePopover === "menu"));
    renderPinnedExtensions(snapshot.pinned_extensions || []);

    const dlCount = snapshot.active_downloads || 0;
    downloadBadge.textContent = String(dlCount);
    downloadBadge.classList.toggle("hidden", dlCount === 0);
    if (downloadDoneDot) {
      downloadDoneDot.classList.toggle("hidden", !snapshot.unread_download_done || dlCount > 0);
    }

    const active = snapshot.active_tab;
    activeState = active;
    otherWindowOpen = Boolean(snapshot.other_window_open);
    if (menuUpdateDot) {
      menuUpdateDot.classList.toggle("hidden", !snapshot.update_available);
    }
    renderTabs(
      snapshot.tabs || [],
      active ? active.id : -1,
      snapshot.groups || [],
      snapshot.split_secondary_id || null
    );
    renderBookmarksBar(snapshot.bookmarks_bar || [], Boolean(snapshot.show_bookmarks_bar));

    if (!active) return;

    btnBack.disabled = !active.can_go_back;
    btnForward.disabled = !active.can_go_forward;

    iconReload.classList.toggle("hidden", active.loading);
    iconStop.classList.toggle("hidden", !active.loading);
    btnReload.title = active.loading ? "Hentikan pemuatan (Esc)" : "Muat ulang (Ctrl+R)";
    btnReload.setAttribute("aria-label", active.loading ? "Hentikan" : "Muat ulang");
    loadBar.classList.toggle("loading", active.loading);

    const tabSwitched = active.id !== lastActiveTabId;
    if (tabSwitched) {
      lastActiveTabId = active.id;
      isOmniboxEditing = false;
    }
    if (!isOmniboxEditing || tabSwitched) {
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
    if (btnPip) {
      btnPip.disabled = active.is_internal;
    }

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

  window.__aegisFocusOmnibox = (quiet = false, clearInput = false) => {
    suppressOmniboxPopoverOnce = Boolean(quiet);
    if (clearInput) {
      isOmniboxEditing = false;
      omniboxInput.value = "";
    }
    omniboxInput.focus();
    if (!clearInput && !quiet) {
      omniboxInput.select();
    }
    if (quiet) {
      setTimeout(() => {
        suppressOmniboxPopoverOnce = false;
      }, 60);
    }
  };

  btnNewTab.addEventListener("click", () => send({ type: "new_tab" }));
  if (btnTabSearch) {
    btnTabSearch.addEventListener("click", () => togglePopover("tabsearch", btnTabSearch));
  }
  if (btnVtabsToggle) {
    btnVtabsToggle.addEventListener("click", () => send({ type: "toggle_vertical_tabs" }));
  }
  if (btnMedia) {
    btnMedia.addEventListener("click", () => togglePopover("media", btnMedia));
  }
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
  if (btnPip) {
    btnPip.addEventListener("click", () => send({ type: "toggle_pip" }));
  }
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
  if (btnProfile) {
    btnProfile.addEventListener("click", () => togglePopover("profiles", btnProfile));
  }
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
          (btnTabSearch && btnTabSearch.contains(target)) ||
          (btnMedia && btnMedia.contains(target)) ||
          (btnExtensions && btnExtensions.contains(target)) ||
          (pinnedExtensions && pinnedExtensions.contains(target)) ||
          btnDownloads.contains(target) ||
          (btnProfile && btnProfile.contains(target)) ||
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
    if (suppressOmniboxPopoverOnce) {
      suppressOmniboxPopoverOnce = false;
      return;
    }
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
      } else if (ev.key.toLowerCase() === "r") {
        ev.preventDefault();
        send({ type: "open_reader_mode" });
      } else if (ev.key.toLowerCase() === "t") {
        ev.preventDefault();
        send({ type: "translate_page" });
      }
    } else if (ev.ctrlKey && !ev.altKey) {
      if (ev.shiftKey && key === "a") {
        ev.preventDefault();
        send({ type: "show_popover", kind: "tabsearch" });
      } else if (ev.shiftKey && key === "t") {
        ev.preventDefault();
        send({ type: "reopen_closed_tab" });
      } else if (ev.shiftKey && key === "n") {
        ev.preventDefault();
        send({ type: "new_tab", private: true });
      } else if (ev.shiftKey && key === "b") {
        ev.preventDefault();
        send({ type: "toggle_bookmarks_bar" });
      } else if (ev.shiftKey && key === "s") {
        ev.preventDefault();
        send({ type: "capture_screenshot" });
      } else if (!ev.shiftKey && key === "k") {
        ev.preventDefault();
        send({ type: "open_palette" });
      } else if (!ev.shiftKey && key === "p") {
        ev.preventDefault();
        send({ type: "print_page" });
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
      } else if (!ev.shiftKey && key === "f") {
        ev.preventDefault();
        send({ type: "open_find" });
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
