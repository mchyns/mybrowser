(() => {
  "use strict";

  const send = (payload) => {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  };

  const root = document.getElementById("popover-root");

  const el = (tag, className, text) => {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  };

  const createKindIcon = (item) => {
    const wrap = el("span", "row-icon");
    if (item.favicon && item.favicon.startsWith("data:image/png;base64,")) {
      const img = document.createElement("img");
      img.src = item.favicon;
      img.alt = "";
      wrap.appendChild(img);
      return wrap;
    }
    if (item.kind === "internal") {
      const img = document.createElement("img");
      img.src = "logo.png";
      img.alt = "";
      wrap.appendChild(img);
      return wrap;
    }
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    if (item.kind === "search") {
      const c = document.createElementNS(ns, "circle");
      c.setAttribute("cx", "7");
      c.setAttribute("cy", "7");
      c.setAttribute("r", "4.3");
      c.setAttribute("fill", "none");
      c.setAttribute("stroke", "currentColor");
      c.setAttribute("stroke-width", "1.4");
      svg.appendChild(c);
      const p = document.createElementNS(ns, "path");
      p.setAttribute("d", "M10.4 10.4l3 3");
      p.setAttribute("stroke", "currentColor");
      p.setAttribute("stroke-width", "1.5");
      p.setAttribute("stroke-linecap", "round");
      svg.appendChild(p);
    } else {
      const c = document.createElementNS(ns, "circle");
      c.setAttribute("cx", "8");
      c.setAttribute("cy", "8");
      c.setAttribute("r", "5.3");
      c.setAttribute("fill", "none");
      c.setAttribute("stroke", "currentColor");
      c.setAttribute("stroke-width", "1.3");
      svg.appendChild(c);
    }
    wrap.appendChild(svg);
    return wrap;
  };

  const renderOmnibox = (data) => {
    const items = data.suggestions || [];
    if (items.length === 0) {
      root.replaceChildren(
        el("div", "empty-note", "Ketik alamat web atau kata kunci untuk mulai menjelajah.")
      );
      return;
    }
    const list = el("div", "list-group");
    const kindLabels = {
      bookmark: "Bookmark",
      history: "Riwayat",
      internal: "Internal",
      search: "Cari",
      url: "Buka",
    };
    for (const item of items) {
      const btn = el("button", "row-item");
      btn.type = "button";
      btn.appendChild(createKindIcon(item));
      const main = el("div", "row-main");
      main.appendChild(el("div", "row-title", item.title));
      main.appendChild(el("div", "row-meta", item.display_url));
      btn.appendChild(main);
      btn.appendChild(el("span", "row-badge", kindLabels[item.kind] || ""));
      btn.addEventListener("mousedown", (ev) => {
        ev.preventDefault();
        send({ type: "navigate", input: item.url });
        send({ type: "hide_popover" });
      });
      list.appendChild(btn);
    }
    root.replaceChildren(list);
  };

  const renderShields = (s) => {
    const frag = document.createDocumentFragment();
    const header = el("div", "panel-header");
    const titleWrap = el("div");
    titleWrap.appendChild(el("h2", "panel-title", "Perisai Privasi"));
    titleWrap.appendChild(
      el(
        "p",
        "panel-subtitle",
        s.is_internal ? "Halaman internal MyBrowser" : s.host || "Situs saat ini"
      )
    );
    header.appendChild(titleWrap);

    if (!s.is_internal) {
      const toggle = el("button", `toggle-btn${s.site_enabled ? " on" : ""}`, s.site_enabled ? "Aktif" : "Nonaktif");
      toggle.type = "button";
      toggle.setAttribute("aria-pressed", String(s.site_enabled));
      toggle.addEventListener("click", () => {
        send({ type: "toggle_shields_for_site" });
      });
      header.appendChild(toggle);
    }
    frag.appendChild(header);

    const hero = el("div", "shields-hero");
    const left = el("div");
    left.appendChild(el("div", "shields-big-count tabular", String(s.blocked_this_tab || 0)));
    left.appendChild(el("div", "shields-big-label", "Iklan dan pelacak diblokir di tab ini"));
    hero.appendChild(left);
    const right = el("div");
    right.appendChild(el("div", "row-title tabular", String(s.total_blocked_lifetime || 0)));
    right.appendChild(el("div", "row-meta", "Total diblokir"));
    hero.appendChild(right);
    frag.appendChild(hero);

    const info = el("div", "list-group");
    const statusRow = el("div", "row-main status-row");
    statusRow.appendChild(el("div", "row-title", s.filter_status));
    statusRow.appendChild(
      el(
        "div",
        "row-meta",
        `Param tracker: ${s.tracker_param_stripping ? "On" : "Off"} | Upgrade HTTPS: ${s.https_upgrade ? "On" : "Off"} | Cosmetic CSS: ${s.cosmetic_filtering ? "On" : "Off"}`
      )
    );
    info.appendChild(statusRow);
    frag.appendChild(info);

    if (Array.isArray(s.recent_blocked) && s.recent_blocked.length > 0) {
      frag.appendChild(el("div", "section-label", "Baru saja diblokir"));
      const ul = el("ul", "blocked-list");
      for (const u of s.recent_blocked.slice(0, 6)) {
        const li = el("li", "blocked-item", u);
        li.title = u;
        ul.appendChild(li);
      }
      frag.appendChild(ul);
    }

    const actions = el("div", "link-row");
    const refreshBtn = el("button", "secondary-btn", "Perbarui filter");
    refreshBtn.type = "button";
    refreshBtn.addEventListener("click", () => {
      send({ type: "refresh_filter_lists" });
    });
    const settingsBtn = el("button", "secondary-btn", "Pengaturan Shields");
    settingsBtn.type = "button";
    settingsBtn.addEventListener("click", () => {
      send({ type: "open_internal", page: "settings", new_tab: true });
      send({ type: "hide_popover" });
    });
    actions.appendChild(refreshBtn);
    actions.appendChild(settingsBtn);
    frag.appendChild(actions);

    root.replaceChildren(frag);
  };

  const renderDownloads = (data) => {
    const frag = document.createDocumentFragment();
    const header = el("div", "panel-header");
    header.appendChild(el("h2", "panel-title", "Unduhan terbaru"));
    const seeAll = el("button", "secondary-btn", "Lihat semua");
    seeAll.type = "button";
    seeAll.addEventListener("click", () => {
      send({ type: "open_internal", page: "downloads", new_tab: true });
      send({ type: "hide_popover" });
    });
    header.appendChild(seeAll);
    frag.appendChild(header);

    const items = data.items || [];
    if (items.length === 0) {
      frag.appendChild(
        el("div", "empty-note", "Belum ada file yang diunduh. Unduhan dari situs web akan muncul di sini.")
      );
      root.replaceChildren(frag);
      return;
    }

    const list = el("div", "list-group");
    const statusMap = {
      in_progress: "Mengunduh",
      completed: "Selesai",
      failed: "Gagal",
    };
    for (const d of items.slice(0, 6)) {
      const btn = el("button", "row-item");
      btn.type = "button";
      const main = el("div", "row-main");
      main.appendChild(el("div", "row-title", d.filename));
      main.appendChild(el("div", "row-meta", statusMap[d.status] || d.status));
      btn.appendChild(main);
      btn.addEventListener("click", () => {
        if (d.status === "completed") {
          send({ type: "open_download", id: d.id });
        } else {
          send({ type: "reveal_download", id: d.id });
        }
        send({ type: "hide_popover" });
      });
      list.appendChild(btn);
    }
    frag.appendChild(list);
    root.replaceChildren(frag);
  };

  const renderMenu = (data) => {
    const items = [
      { label: "Tab Baru", hint: "Ctrl+T", cmd: { type: "new_tab" } },
      { label: "Tab Privat", hint: "Ctrl+Shift+N", cmd: { type: "new_tab", private: true } },
      {
        label: "Buka kembali tab tertutup",
        hint: "Ctrl+Shift+T",
        disabled: !data.can_reopen_closed,
        cmd: { type: "reopen_closed_tab" },
      },
      { divider: true },
      { label: "Bookmark", hint: "Ctrl+D", cmd: { type: "open_internal", page: "bookmarks", new_tab: true } },
      {
        label: data.show_bookmarks_bar ? "Tutup bilah bookmark" : "Bilah bookmark",
        hint: "Ctrl+Shift+B",
        cmd: { type: "toggle_bookmarks_bar" },
      },
      { label: "Riwayat", hint: "Ctrl+H", cmd: { type: "open_internal", page: "history", new_tab: true } },
      { label: "Unduhan", hint: "Ctrl+J", cmd: { type: "open_internal", page: "downloads", new_tab: true } },
      { label: "Ekstensi", hint: "", cmd: { type: "open_internal", page: "extensions", new_tab: true } },
      { divider: true },
      { label: `Zoom: ${data.zoom_percent || 100}% (Reset)`, hint: "Ctrl+0", cmd: { type: "zoom_reset" } },
      { label: "Layar Penuh", hint: "F11", cmd: { type: "toggle_fullscreen" } },
      { label: "Buka DevTools", hint: "F12", cmd: { type: "toggle_dev_tools" } },
      { divider: true },
      { label: "Pengaturan", hint: "", cmd: { type: "open_internal", page: "settings", new_tab: true } },
    ];

    const list = el("div", "list-group");
    for (const item of items) {
      if (item.divider) {
        list.appendChild(el("div", "divider"));
        continue;
      }
      const btn = el("button", "row-item");
      btn.type = "button";
      btn.disabled = Boolean(item.disabled);
      btn.appendChild(el("span", "row-title", item.label));
      if (item.hint) btn.appendChild(el("span", "row-badge", item.hint));
      btn.addEventListener("click", () => {
        send(item.cmd);
        send({ type: "hide_popover" });
      });
      list.appendChild(btn);
    }
    root.replaceChildren(list);
  };

  let expandedExtPopId = null;

  const makeSvg = (viewBox, paths) => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", viewBox);
    svg.setAttribute("aria-hidden", "true");
    for (const def of paths) {
      const p = document.createElementNS(ns, def.tag || "path");
      for (const [k, v] of Object.entries(def)) {
        if (k !== "tag") p.setAttribute(k, v);
      }
      svg.appendChild(p);
    }
    return svg;
  };

  const renderExtensions = (data) => {
    const frag = document.createDocumentFragment();

    const header = el("div", "ext-pop-header");
    header.appendChild(el("h2", "panel-title", "Ekstensi"));
    const closeBtn = el("button", "ext-pop-close");
    closeBtn.type = "button";
    closeBtn.title = "Tutup";
    closeBtn.setAttribute("aria-label", "Tutup menu ekstensi");
    closeBtn.appendChild(
      makeSvg("0 0 12 12", [
        { d: "M2.5 2.5l7 7m0-7l-7 7", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round" },
      ])
    );
    closeBtn.addEventListener("click", () => send({ type: "hide_popover" }));
    header.appendChild(closeBtn);
    frag.appendChild(header);

    const scroll = el("div", "ext-pop-scroll");
    const items = Array.isArray(data.items) ? data.items : [];

    const appendGroup = (title, subtitle, groupItems) => {
      if (groupItems.length === 0) return;
      const head = el("div", "ext-pop-group-head");
      head.appendChild(el("div", "ext-pop-group-title", title));
      head.appendChild(el("div", "ext-pop-group-sub", subtitle));
      scroll.appendChild(head);

      for (const ext of groupItems) {
        const wrap = el("div", "ext-pop-item");
        const row = el("div", `ext-pop-row${ext.enabled ? "" : " is-disabled"}`);

        const mainBtn = el("button", "ext-pop-main");
        mainBtn.type = "button";
        mainBtn.title = ext.enabled
          ? ext.popup_page
            ? `Buka ${ext.name}`
            : `Kelola ${ext.name}`
          : `${ext.name} (Nonaktif)`;

        const iconBox = el("span", "ext-pop-icon");
        if (ext.icon && ext.icon.startsWith("data:image/")) {
          const img = document.createElement("img");
          img.src = ext.icon;
          img.alt = "";
          iconBox.appendChild(img);
        } else {
          iconBox.appendChild(
            makeSvg("0 0 24 24", [
              {
                d: "M10.5 4a2 2 0 1 1 4 0v1h3a1 1 0 0 1 1 1v3h1a2 2 0 1 1 0 4h-1v3a1 1 0 0 1-1 1h-3v1a2 2 0 1 1-4 0v-1h-3a1 1 0 0 1-1-1v-3h-1a2 2 0 1 1 0-4h1V6a1 1 0 0 1 1-1h3V4z",
                fill: "none",
                stroke: "currentColor",
                "stroke-width": "1.6",
                "stroke-linejoin": "round",
              },
            ])
          );
        }
        const textWrap = el("span", "ext-pop-text");
        textWrap.appendChild(el("span", "ext-pop-name", ext.name || ext.id));
        if (!ext.enabled) {
          textWrap.appendChild(el("span", "ext-pop-meta", "Nonaktif"));
        }
        mainBtn.appendChild(iconBox);
        mainBtn.appendChild(textWrap);
        mainBtn.addEventListener("click", () => {
          send({ type: "open_extension_action", id: ext.id });
        });

        const pinBtn = el("button", `ext-pop-icon-btn${ext.pinned ? " is-pinned" : ""}`);
        pinBtn.type = "button";
        pinBtn.setAttribute("aria-pressed", String(Boolean(ext.pinned)));
        pinBtn.title = ext.pinned ? "Lepas pin dari toolbar" : "Pin ke toolbar";
        pinBtn.setAttribute("aria-label", ext.pinned ? `Lepas pin ${ext.name}` : `Pin ${ext.name}`);
        pinBtn.appendChild(
          makeSvg(
            "0 0 24 24",
            ext.pinned
              ? [
                  { d: "M9 4h6l-1 6 3 3v2H7v-2l3-3-1-6z", fill: "currentColor", stroke: "currentColor", "stroke-width": "1.4", "stroke-linejoin": "round" },
                  { d: "M12 15v5", stroke: "currentColor", "stroke-width": "1.8", "stroke-linecap": "round" },
                  { d: "M4 4l16 16", stroke: "currentColor", "stroke-width": "1.8", "stroke-linecap": "round" },
                ]
              : [
                  { d: "M9 4h6l-1 6 3 3v2H7v-2l3-3-1-6z", fill: "none", stroke: "currentColor", "stroke-width": "1.6", "stroke-linejoin": "round" },
                  { d: "M12 15v5", stroke: "currentColor", "stroke-width": "1.7", "stroke-linecap": "round" },
                ]
          )
        );
        pinBtn.addEventListener("click", () => {
          send({ type: "toggle_pin_extension", id: ext.id });
        });

        const moreBtn = el("button", "ext-pop-icon-btn");
        moreBtn.type = "button";
        moreBtn.title = "Opsi lainnya";
        moreBtn.setAttribute("aria-label", `Opsi ${ext.name}`);
        moreBtn.setAttribute("aria-expanded", String(expandedExtPopId === ext.id));
        moreBtn.appendChild(
          makeSvg("0 0 16 16", [
            { tag: "circle", cx: "8", cy: "3.5", r: "1.25", fill: "currentColor" },
            { tag: "circle", cx: "8", cy: "8", r: "1.25", fill: "currentColor" },
            { tag: "circle", cx: "8", cy: "12.5", r: "1.25", fill: "currentColor" },
          ])
        );
        moreBtn.addEventListener("click", () => {
          expandedExtPopId = expandedExtPopId === ext.id ? null : ext.id;
          renderExtensions(data);
        });

        row.appendChild(mainBtn);
        row.appendChild(pinBtn);
        row.appendChild(moreBtn);
        wrap.appendChild(row);

        if (expandedExtPopId === ext.id) {
          const actions = el("div", "ext-pop-inline-actions");
          const togBtn = el("button", "ext-pop-mini-btn", ext.enabled ? "Nonaktifkan" : "Aktifkan");
          togBtn.type = "button";
          togBtn.addEventListener("click", () => {
            expandedExtPopId = null;
            send({ type: "toggle_extension", id: ext.id, enabled: !ext.enabled });
          });
          actions.appendChild(togBtn);

          if (ext.options_page) {
            const optBtn = el("button", "ext-pop-mini-btn", "Opsi");
            optBtn.type = "button";
            optBtn.addEventListener("click", () => {
              expandedExtPopId = null;
              send({ type: "open_extension_options", id: ext.id });
            });
            actions.appendChild(optBtn);
          }

          const delBtn = el("button", "ext-pop-mini-btn danger", "Hapus");
          delBtn.type = "button";
          delBtn.addEventListener("click", () => {
            expandedExtPopId = null;
            send({ type: "remove_extension", id: ext.id });
          });
          actions.appendChild(delBtn);

          wrap.appendChild(actions);
        }

        scroll.appendChild(wrap);
      }
    };

    if (items.length === 0) {
      scroll.appendChild(
        el(
          "div",
          "empty-note",
          "Belum ada ekstensi terpasang. Klik \"Kelola ekstensi\" di bawah untuk memasang dari Chrome Web Store."
        )
      );
    } else {
      const fullAccess = items.filter((e) => e.has_site_access);
      const noAccess = items.filter((e) => !e.has_site_access);
      appendGroup(
        "Akses penuh",
        "Ekstensi ini dapat melihat dan mengubah data di situs ini.",
        fullAccess
      );
      appendGroup(
        "Tidak perlu akses situs",
        "Ekstensi ini tidak perlu membaca data situs ini.",
        noAccess
      );
    }

    frag.appendChild(scroll);

    const footer = el("div", "ext-pop-footer");
    const manageBtn = el("button", "ext-pop-manage");
    manageBtn.type = "button";
    manageBtn.appendChild(
      makeSvg("0 0 24 24", [
        { tag: "circle", cx: "12", cy: "12", r: "3.2", fill: "none", stroke: "currentColor", "stroke-width": "1.7" },
        {
          d: "M12 2.8l1.6 2.1 2.6-.3.8 2.5 2.4 1-.6 2.6L21 12l-2.2 1.3.6 2.6-2.4 1-.8 2.5-2.6-.3L12 21.2l-1.6-2.1-2.6.3-.8-2.5-2.4-1 .6-2.6L3 12l2.2-1.3-.6-2.6 2.4-1 .8-2.5 2.6.3L12 2.8z",
          fill: "none",
          stroke: "currentColor",
          "stroke-width": "1.5",
          "stroke-linejoin": "round",
        },
      ])
    );
    manageBtn.appendChild(el("span", "", "Kelola ekstensi"));
    manageBtn.addEventListener("click", () => {
      expandedExtPopId = null;
      send({ type: "open_internal", page: "extensions", new_tab: true });
      send({ type: "hide_popover" });
    });
    footer.appendChild(manageBtn);
    frag.appendChild(footer);

    root.replaceChildren(frag);
  };

  const formatMemBytes = (bytes, shared) => {
    if (!bytes || bytes <= 0) return "Mengukur...";
    const mb = bytes / (1024 * 1024);
    const label =
      mb >= 1024
        ? `${(mb / 1024).toFixed(2).replace(".", ",")} GB`
        : `${Math.round(mb)} MB`;
    return shared ? `~${label}` : label;
  };

  const renderTabCard = (data) => {
    const frag = document.createDocumentFragment();
    const head = el("div", "tabcard-head");
    head.appendChild(el("p", "tabcard-title", data.title || "Tab"));
    head.appendChild(
      el(
        "p",
        "tabcard-sub",
        data.is_private ? `${data.subtitle || ""} (Privat)` : data.subtitle || ""
      )
    );
    frag.appendChild(head);

    const memRow = el("div", "tabcard-mem");
    const left = el("span", "tabcard-mem-left");
    left.appendChild(
      makeSvg("0 0 16 16", [
        { tag: "rect", x: "2.5", y: "4", width: "11", height: "8", rx: "1.4", fill: "none", stroke: "currentColor", "stroke-width": "1.3" },
        { d: "M5 6.8v2.4M8 6.8v2.4M11 6.8v2.4", stroke: "currentColor", "stroke-width": "1.4", "stroke-linecap": "round" },
      ])
    );
    left.appendChild(el("span", "", data.memory_shared ? "Memori (proses bersama)" : "Penggunaan memori"));
    memRow.appendChild(left);
    memRow.appendChild(
      el("span", "tabcard-mem-val tabular", formatMemBytes(data.memory_bytes, data.memory_shared))
    );
    frag.appendChild(memRow);

    root.replaceChildren(frag);
  };

  const renderSidebarAdd = (data) => {
    const frag = document.createDocumentFragment();
    if (!data.can_add) {
      frag.appendChild(el("p", "sbadd-title", "Tambahkan ke Sidebar"));
      frag.appendChild(
        el("p", "sbadd-empty", "Buka situs web terlebih dahulu untuk menyematkannya ke sidebar.")
      );
      root.replaceChildren(frag);
      return;
    }

    if (data.already_added) {
      frag.appendChild(el("p", "sbadd-title", "Sudah di Sidebar"));
      const rmBtn = el("button", "sbadd-btn danger", `Hapus ${data.host || data.title}`);
      rmBtn.type = "button";
      rmBtn.addEventListener("click", () => {
        send({ type: "remove_sidebar_item", url: data.url });
        send({ type: "hide_popover" });
      });
      frag.appendChild(rmBtn);
    } else {
      frag.appendChild(el("p", "sbadd-title", "Tambahkan ke Sidebar"));
      const addBtn = el("button", "sbadd-btn", data.host || data.title || data.url);
      addBtn.type = "button";
      addBtn.addEventListener("click", () => {
        send({
          type: "add_sidebar_item",
          title: data.title || data.host || data.url,
          url: data.url,
        });
        send({ type: "hide_popover" });
      });
      frag.appendChild(addBtn);
    }
    root.replaceChildren(frag);
  };

  window.__aegisPopover = (payload) => {
    if (!payload) return;
    document.documentElement.dataset.theme = payload.theme_resolved || "light";
    root.scrollTop = 0;
    root.classList.toggle("is-tabcard", payload.kind === "tabcard");
    root.classList.toggle("is-sidebar-add", payload.kind === "sidebar_add");
    if (payload.kind === "omnibox") renderOmnibox(payload);
    else if (payload.kind === "shields") renderShields(payload.shields || {});
    else if (payload.kind === "downloads") renderDownloads(payload);
    else if (payload.kind === "extensions") renderExtensions(payload);
    else if (payload.kind === "menu") renderMenu(payload);
    else if (payload.kind === "tabcard") renderTabCard(payload);
    else if (payload.kind === "sidebar_add") renderSidebarAdd(payload);
  };

  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      send({ type: "hide_popover" });
    }
  });

  send({ type: "popover_ready" });
})();
