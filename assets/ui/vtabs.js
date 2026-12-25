(() => {
  "use strict";

  const send = (payload) => {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  };

  const listEl = document.getElementById("vtabs-list");
  const newBtn = document.getElementById("btn-vtabs-new");
  const collapseBtn = document.getElementById("btn-vtabs-collapse");
  const searchBtn = document.getElementById("btn-vtabs-search");
  const horizBtn = document.getElementById("btn-vtabs-horizontal");

  let draggedId = null;
  let lastSig = "";

  if (newBtn) {
    newBtn.addEventListener("click", () => send({ type: "new_tab", private: false }));
  }
  if (collapseBtn) {
    collapseBtn.addEventListener("click", () => send({ type: "toggle_vertical_tabs_collapse" }));
  }
  if (searchBtn) {
    searchBtn.addEventListener("click", () => send({ type: "show_popover", kind: "tabsearch" }));
  }
  if (horizBtn) {
    horizBtn.addEventListener("click", () => send({ type: "toggle_vertical_tabs" }));
  }

  function makeFavicon(tab) {
    if (tab.favicon && tab.favicon.startsWith("data:image/png;base64,")) {
      const img = document.createElement("img");
      img.className = "vt-fav";
      img.src = tab.favicon;
      img.alt = "";
      return img;
    }
    const span = document.createElement("span");
    span.className = "vt-fav-fallback";
    span.textContent = (tab.title || tab.display_url || "T").trim().charAt(0).toUpperCase();
    return span;
  }

  window.__aegisVtabs = (payload) => {
    if (!payload) return;
    document.documentElement.dataset.theme = payload.theme_resolved || "light";
    document.body.classList.toggle("collapsed", Boolean(payload.collapsed));
    if (!listEl) return;

    const tabs = Array.isArray(payload.tabs) ? payload.tabs : [];
    const groups = Array.isArray(payload.groups) ? payload.groups : [];
    const activeId = payload.active_id;
    const sig = JSON.stringify({
      activeId,
      collapsed: Boolean(payload.collapsed),
      groups,
      tabs: tabs.map((t) => [
        t.id,
        t.title,
        t.favicon ? t.favicon.length : 0,
        t.playing_audio,
        t.muted,
        t.sleeping,
        t.pinned,
        t.group_id,
      ]),
    });
    if (sig === lastSig) return;
    lastSig = sig;

    const groupMap = new Map(groups.map((g) => [g.id, g]));
    const renderedGroups = new Set();
    const frag = document.createDocumentFragment();

    tabs.forEach((tab, idx) => {
      if (tab.group_id && groupMap.has(tab.group_id)) {
        const g = groupMap.get(tab.group_id);
        if (!renderedGroups.has(g.id)) {
          renderedGroups.add(g.id);
          const gh = document.createElement("button");
          gh.type = "button";
          gh.className = "vt-group-header";
          gh.title = `Grup: ${g.name}`;
          const dot = document.createElement("span");
          dot.className = `vt-group-dot vt-group-${g.color || "blue"}`;
          const lbl = document.createElement("span");
          lbl.textContent = g.name;
          gh.append(dot, lbl);
          gh.addEventListener("click", () =>
            send({ type: "toggle_group_collapse", group_id: g.id })
          );
          frag.appendChild(gh);
        }
        if (g.collapsed && tab.id !== activeId) {
          return;
        }
      }

      const row = document.createElement("div");
      row.className = `vt-tab${tab.id === activeId ? " active" : ""}${tab.sleeping ? " sleeping" : ""}`;
      row.setAttribute("role", "tab");
      row.setAttribute("aria-selected", tab.id === activeId ? "true" : "false");
      row.title = tab.title || tab.display_url || "Tab";
      row.draggable = true;

      row.appendChild(makeFavicon(tab));

      const title = document.createElement("span");
      title.className = "vt-title";
      title.textContent = tab.title || tab.display_url || "Tab Baru";
      row.appendChild(title);

      if (tab.playing_audio || tab.muted) {
        const audioBtn = document.createElement("button");
        audioBtn.type = "button";
        audioBtn.className = "vt-audio";
        audioBtn.title = tab.muted ? "Bunyikan tab" : "Bisukan tab";
        audioBtn.innerHTML = tab.muted
          ? '<svg viewBox="0 0 16 16"><path d="M2.5 6h2.8L8.5 3.3v9.4L5.3 10H2.5V6z" fill="none" stroke="currentColor" stroke-width="1.3"/><path d="M11 6l3.5 4m0-4L11 10" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg>'
          : '<svg viewBox="0 0 16 16"><path d="M2.5 6h2.8L8.5 3.3v9.4L5.3 10H2.5V6z" fill="none" stroke="currentColor" stroke-width="1.3"/><path d="M11 5.5a3.5 3.5 0 0 1 0 5" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg>';
        audioBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          send({ type: "toggle_mute_tab", id: tab.id });
        });
        row.appendChild(audioBtn);
      }

      if (!tab.pinned) {
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "vt-close";
        closeBtn.title = "Tutup tab";
        closeBtn.setAttribute("aria-label", `Tutup ${tab.title || "tab"}`);
        closeBtn.innerHTML =
          '<svg viewBox="0 0 12 12"><path d="M2.5 2.5l7 7m0-7l-7 7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>';
        closeBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          send({ type: "close_tab", id: tab.id });
        });
        row.appendChild(closeBtn);
      }

      row.addEventListener("click", () => send({ type: "switch_tab", id: tab.id }));
      row.addEventListener("contextmenu", (ev) => {
        ev.preventDefault();
        const r = row.getBoundingClientRect();
        send({
          type: "show_tab_menu",
          id: tab.id,
          anchor_x: r.right,
          anchor_width: r.width,
          anchor_y: r.top,
        });
      });
      row.addEventListener("dragstart", (ev) => {
        draggedId = tab.id;
        row.classList.add("dragging");
        if (ev.dataTransfer) {
          ev.dataTransfer.effectAllowed = "move";
          ev.dataTransfer.setData("text/plain", String(tab.id));
        }
      });
      row.addEventListener("dragend", () => {
        draggedId = null;
        row.classList.remove("dragging");
        listEl.querySelectorAll(".drag-over").forEach((el) => el.classList.remove("drag-over"));
      });
      row.addEventListener("dragover", (ev) => {
        if (draggedId == null || draggedId === tab.id) return;
        ev.preventDefault();
        row.classList.add("drag-over");
      });
      row.addEventListener("dragleave", () => row.classList.remove("drag-over"));
      row.addEventListener("drop", (ev) => {
        ev.preventDefault();
        row.classList.remove("drag-over");
        if (draggedId != null && draggedId !== tab.id) {
          send({ type: "move_tab", id: draggedId, to_index: idx });
        }
      });

      frag.appendChild(row);
    });

    listEl.replaceChildren(frag);
  };

  send({ type: "vtabs_ready" });
})();
