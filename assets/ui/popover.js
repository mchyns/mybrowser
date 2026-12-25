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

    if (data.banner) {
      frag.appendChild(el("div", "dl-done-banner", data.banner));
    }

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
      paused: "Dijeda",
      completed: "Selesai",
      failed: "Gagal",
      canceled: "Dibatalkan",
    };
    const fmtBytes = (b) => {
      if (!b || b <= 0) return "0 B";
      if (b >= 1024 * 1024) return `${(b / (1024 * 1024)).toFixed(1)} MB`;
      if (b >= 1024) return `${Math.round(b / 1024)} KB`;
      return `${b} B`;
    };
    for (const d of items.slice(0, 6)) {
      const card = el("div", "dl-pop-item");
      const top = el("div", "dl-pop-top");
      const main = el("div", "row-main");
      main.appendChild(el("div", "row-title", d.filename));
      const metaText =
        d.status === "in_progress" || d.status === "paused"
          ? d.total_bytes > 0
            ? `${statusMap[d.status]} | ${fmtBytes(d.bytes_received)} / ${fmtBytes(d.total_bytes)}`
            : `${statusMap[d.status]} | ${fmtBytes(d.bytes_received)}`
          : statusMap[d.status] || d.status;
      main.appendChild(el("div", "row-meta", metaText));
      top.appendChild(main);

      const acts = el("div", "dl-pop-actions");
      if (d.status === "in_progress") {
        const pBtn = el("button", "ext-pop-mini-btn", "Jeda");
        pBtn.type = "button";
        pBtn.addEventListener("click", () => send({ type: "pause_download", id: d.id }));
        const cBtn = el("button", "ext-pop-mini-btn danger", "Batal");
        cBtn.type = "button";
        cBtn.addEventListener("click", () => send({ type: "cancel_download", id: d.id }));
        acts.appendChild(pBtn);
        acts.appendChild(cBtn);
      } else if (d.status === "paused") {
        const rBtn = el("button", "ext-pop-mini-btn", "Lanjut");
        rBtn.type = "button";
        rBtn.addEventListener("click", () => send({ type: "resume_download", id: d.id }));
        const cBtn = el("button", "ext-pop-mini-btn danger", "Batal");
        cBtn.type = "button";
        cBtn.addEventListener("click", () => send({ type: "cancel_download", id: d.id }));
        acts.appendChild(rBtn);
        acts.appendChild(cBtn);
      } else {
        const oBtn = el("button", "ext-pop-mini-btn", d.status === "completed" ? "Buka" : "Folder");
        oBtn.type = "button";
        oBtn.addEventListener("click", () => {
          send({ type: d.status === "completed" ? "open_download" : "reveal_download", id: d.id });
          send({ type: "hide_popover" });
        });
        acts.appendChild(oBtn);
      }
      top.appendChild(acts);
      card.appendChild(top);

      if ((d.status === "in_progress" || d.status === "paused") && d.total_bytes > 0) {
        const prog = document.createElement("progress");
        prog.className = "dl-progress";
        prog.max = 100;
        prog.value = Math.min(100, Math.round((d.bytes_received * 100) / d.total_bytes));
        card.appendChild(prog);
      }
      list.appendChild(card);
    }
    frag.appendChild(list);
    root.replaceChildren(frag);
  };

  const renderMenu = (data) => {
    const items = [
      { label: "Command Palette", hint: "Ctrl+K", cmd: { type: "open_palette" } },
      { label: "Cari Tab", hint: "Ctrl+Shift+A", cmd: { type: "show_popover", kind: "tabsearch" } },
      {
        label: data.vertical_tabs ? "Matikan Tab Vertikal" : "Aktifkan Tab Vertikal",
        hint: "",
        cmd: { type: "toggle_vertical_tabs" },
      },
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
      { label: "Workspace", hint: "", cmd: { type: "open_internal", page: "workspaces", new_tab: true } },
      { label: "Brankas Sandi", hint: "", cmd: { type: "open_internal", page: "passwords", new_tab: true } },
      { label: "Riwayat", hint: "Ctrl+H", cmd: { type: "open_internal", page: "history", new_tab: true } },
      { label: "Unduhan", hint: "Ctrl+J", cmd: { type: "open_internal", page: "downloads", new_tab: true } },
      { label: "Ekstensi", hint: "", cmd: { type: "open_internal", page: "extensions", new_tab: true } },
      { divider: true },
      { label: "Mode Baca (Reader View)", hint: "Alt+R", cmd: { type: "open_reader_mode" } },
      { label: "Terjemahkan halaman", hint: "Alt+T", cmd: { type: "translate_page" } },
      { label: "Cetak / Simpan PDF", hint: "Ctrl+P", cmd: { type: "print_page" } },
      { label: "Screenshot halaman", hint: "Ctrl+Shift+S", cmd: { type: "capture_screenshot" } },
      { label: "Picture-in-Picture", hint: "", cmd: { type: "toggle_pip" } },
      { label: "Rapikan tab per domain", hint: "", cmd: { type: "auto_group_tabs_by_domain" } },
      { label: "Tutup tab duplikat", hint: "", cmd: { type: "close_duplicate_tabs" } },
      { label: `Zoom: ${data.zoom_percent || 100}% (Reset)`, hint: "Ctrl+0", cmd: { type: "zoom_reset" } },
      { label: "Cari di halaman", hint: "Ctrl+F", cmd: { type: "open_find" } },
      ...(data.split_active ? [{ label: "Tutup Split View", hint: "", cmd: { type: "close_split_view" } }] : []),
      { label: "Layar Penuh", hint: "F11", cmd: { type: "toggle_fullscreen" } },
      { label: "Buka DevTools", hint: "F12", cmd: { type: "toggle_dev_tools" } },
      { divider: true },
      { label: "Pengaturan", hint: "", cmd: { type: "open_internal", page: "settings", new_tab: true } },
    ];

    const list = el("div", "list-group");
    if (data.update_available && data.update_available.version) {
      const downloading = Boolean(data.update_downloading);
      const pct = data.update_progress_pct || 0;
      const upd = el(
        "button",
        "menu-update-banner",
        downloading
          ? `Mengunduh v${data.update_available.version}... ${pct}%`
          : `Perbarui otomatis ke v${data.update_available.version}`
      );
      upd.type = "button";
      upd.disabled = downloading;
      upd.addEventListener("click", () => {
        send({ type: "install_update" });
        send({ type: "hide_popover" });
      });
      list.appendChild(upd);
    }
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

  let findInputRef = null;
  let findCountRef = null;

  const renderFind = (data) => {
    const countText =
      data.query && data.query.length > 0
        ? data.total > 0
          ? `${data.active_index}/${data.total}`
          : "0/0"
        : "";
    if (findInputRef && root.classList.contains("is-find") && root.contains(findInputRef)) {
      if (findCountRef) findCountRef.textContent = countText;
      return;
    }

    const input = document.createElement("input");
    input.type = "text";
    input.className = "find-input";
    input.placeholder = "Cari di halaman...";
    input.value = data.query || "";
    input.addEventListener("input", () => {
      send({ type: "find_update", query: input.value, case_sensitive: false });
    });
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        send({ type: ev.shiftKey ? "find_prev" : "find_next" });
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        send({ type: "find_close" });
      }
    });

    const countEl = el("span", "find-count tabular", countText);

    const prevBtn = el("button", "find-btn");
    prevBtn.type = "button";
    prevBtn.title = "Sebelumnya (Shift+Enter)";
    prevBtn.appendChild(makeSvg("0 0 12 12", [{ d: "M2.5 7.5L6 4l3.5 3.5", fill: "none", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round", "stroke-linejoin": "round" }]));
    prevBtn.addEventListener("click", () => send({ type: "find_prev" }));

    const nextBtn = el("button", "find-btn");
    nextBtn.type = "button";
    nextBtn.title = "Berikutnya (Enter)";
    nextBtn.appendChild(makeSvg("0 0 12 12", [{ d: "M2.5 4.5L6 8l3.5-3.5", fill: "none", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round", "stroke-linejoin": "round" }]));
    nextBtn.addEventListener("click", () => send({ type: "find_next" }));

    const closeBtn = el("button", "find-btn");
    closeBtn.type = "button";
    closeBtn.title = "Tutup (Esc)";
    closeBtn.appendChild(makeSvg("0 0 12 12", [{ d: "M2.8 2.8l6.4 6.4m0-6.4L2.8 9.2", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round" }]));
    closeBtn.addEventListener("click", () => send({ type: "find_close" }));

    findInputRef = input;
    findCountRef = countEl;
    root.replaceChildren(input, countEl, prevBtn, nextBtn, closeBtn);
    setTimeout(() => {
      input.focus();
      input.select();
    }, 20);
  };

  const renderTabMenu = (data) => {
    const tid = data.tab_id;
    const list = el("div", "list-group");
    const addAction = (label, cmd, disabled = false) => {
      const btn = el("button", "row-item");
      btn.type = "button";
      btn.disabled = disabled;
      btn.appendChild(el("span", "row-title", label));
      btn.addEventListener("click", () => {
        send(cmd);
        send({ type: "hide_popover" });
      });
      list.appendChild(btn);
    };

    addAction(data.pinned ? "Lepas pin tab" : "Pin tab", { type: "toggle_pin_tab", id: tid });
    addAction("Duplikat tab", { type: "duplicate_tab", id: tid });
    addAction(data.muted ? "Aktifkan suara tab" : "Bisukan tab", { type: "toggle_mute_tab", id: tid });
    if (data.has_split) {
      addAction("Tutup Split View", { type: "close_split_view" });
    } else if (!data.is_active) {
      addAction("Tampilkan di Split View", { type: "open_split_view", tab_id: tid });
    }
    if (data.other_window_open) {
      addAction("Gabungkan ke jendela lain", { type: "merge_tab_to_other_window", id: tid });
    }

    list.appendChild(el("div", "divider"));
    list.appendChild(el("div", "section-label", "Grup tab"));
    const swatches = el("div", "tabmenu-swatches");
    for (const [color, label] of [
      ["blue", "Biru"],
      ["emerald", "Hijau"],
      ["amber", "Kuning"],
      ["rose", "Merah"],
      ["violet", "Ungu"],
      ["slate", "Abu"],
    ]) {
      const sw = el("button", `tabmenu-swatch color-${color}`);
      sw.type = "button";
      sw.title = `Grup baru: ${label}`;
      sw.addEventListener("click", () => {
        send({ type: "create_tab_group", tab_id: tid, name: label, color });
        send({ type: "hide_popover" });
      });
      swatches.appendChild(sw);
    }
    list.appendChild(swatches);
    for (const g of data.groups || []) {
      if (g.id !== data.group_id) {
        addAction(`Masuk grup: ${g.name}`, { type: "add_tab_to_group", tab_id: tid, group_id: g.id });
      }
    }
    if (data.group_id) {
      addAction("Keluarkan dari grup", { type: "remove_tab_from_group", tab_id: tid });
    }

    list.appendChild(el("div", "divider"));
    addAction("Kelompokkan tab per domain", { type: "auto_group_tabs_by_domain" });
    addAction("Tutup tab duplikat", { type: "close_duplicate_tabs" });
    addAction("Tutup tab lain", { type: "close_other_tabs", id: tid });
    addAction("Tutup tab di kanan", { type: "close_tabs_right", id: tid });
    root.replaceChildren(list);
  };

  const renderPalette = (data) => {
    const actions = [
      { badge: "Aksi", title: "Toggle Tab Vertikal", sub: "Pindahkan tab ke panel kiri", cmd: { type: "run_palette_action", action: "vertical_tabs" } },
      { badge: "Aksi", title: "Cari Tab Cepat", sub: "Ctrl+Shift+A", cmd: { type: "run_palette_action", action: "tab_search" } },
      { badge: "Aksi", title: "Kontrol Media", sub: "Putar / jeda / bisukan tab media", cmd: { type: "run_palette_action", action: "media" } },
      { badge: "Aksi", title: "Daftar Baca (Reading List)", sub: "Artikel baca nanti di sidebar", cmd: { type: "run_palette_action", action: "reading_list" } },
      { badge: "Aksi", title: "Catatan Cepat (Notes)", sub: "Notepad lokal di sidebar", cmd: { type: "run_palette_action", action: "notes" } },
      { badge: "Aksi", title: "Mode Baca (Reader View)", sub: "Alt+R", cmd: { type: "run_palette_action", action: "reader" } },
      { badge: "Aksi", title: "Screenshot Halaman (PNG)", sub: "Ctrl+Shift+S", cmd: { type: "run_palette_action", action: "screenshot" } },
      { badge: "Aksi", title: "Cetak / Simpan PDF", sub: "Ctrl+P", cmd: { type: "run_palette_action", action: "print" } },
      { badge: "Aksi", title: "Terjemahkan Halaman ke Indonesia", sub: "Alt+T", cmd: { type: "run_palette_action", action: "translate" } },
      { badge: "Aksi", title: "Kelompokkan Tab per Domain", sub: "Rapikan tab otomatis", cmd: { type: "run_palette_action", action: "auto_group" } },
      { badge: "Aksi", title: "Tutup Tab Duplikat", sub: "Hapus tab dengan URL sama", cmd: { type: "run_palette_action", action: "close_dupes" } },
      { badge: "Aksi", title: "Picture-in-Picture Video", sub: "Keluarkan video melayang", cmd: { type: "run_palette_action", action: "pip" } },
      { badge: "Aksi", title: "Buka Workspace", sub: "Kelola kumpulan tab tersimpan", cmd: { type: "run_palette_action", action: "workspaces" } },
      { badge: "Aksi", title: "Buka Brankas Sandi", sub: "Vault lokal terenkripsi DPAPI", cmd: { type: "run_palette_action", action: "passwords" } },
      { badge: "Aksi", title: "Ekspor Bookmark ke HTML", sub: "Format standar Chrome/Brave/Edge", cmd: { type: "run_palette_action", action: "export_bookmarks" } },
      { badge: "Aksi", title: "Tab Baru", sub: "Ctrl+T", cmd: { type: "run_palette_action", action: "new_tab" } },
      { badge: "Aksi", title: "Tab Privat", sub: "Ctrl+Shift+N", cmd: { type: "run_palette_action", action: "private_tab" } },
      { badge: "Aksi", title: "Cari di Halaman", sub: "Ctrl+F", cmd: { type: "run_palette_action", action: "find" } },
      { badge: "Aksi", title: "Layar Penuh", sub: "F11", cmd: { type: "run_palette_action", action: "fullscreen" } },
      { badge: "Aksi", title: "Bookmark", sub: "mybrowser://bookmarks", cmd: { type: "run_palette_action", action: "bookmarks" } },
      { badge: "Aksi", title: "Riwayat", sub: "Ctrl+H", cmd: { type: "run_palette_action", action: "history" } },
      { badge: "Aksi", title: "Unduhan", sub: "Ctrl+J", cmd: { type: "run_palette_action", action: "downloads" } },
      { badge: "Aksi", title: "Ekstensi", sub: "mybrowser://extensions", cmd: { type: "run_palette_action", action: "extensions" } },
      { badge: "Aksi", title: "Pengaturan", sub: "mybrowser://settings", cmd: { type: "run_palette_action", action: "settings" } },
      { badge: "Aksi", title: "Periksa Pembaruan", sub: "Cek rilis GitHub terbaru", cmd: { type: "run_palette_action", action: "update" } },
    ];
    const pool = [];
    for (const t of data.tabs || []) {
      pool.push({
        badge: t.detached ? "Tab (Terpisah)" : "Tab",
        title: t.title || t.url,
        sub: t.url || "",
        cmd: { type: "switch_tab", id: t.id },
      });
    }
    for (const w of data.workspaces || []) {
      pool.push({
        badge: "Workspace",
        title: w.name,
        sub: `${(w.tabs || []).length} tab tersimpan`,
        cmd: { type: "open_workspace", id: w.id, replace: false },
      });
    }
    for (const a of actions) pool.push(a);
    for (const b of data.bookmarks || []) {
      pool.push({
        badge: "Bookmark",
        title: b.title || b.url,
        sub: b.url,
        cmd: { type: "navigate", input: b.url },
      });
    }
    for (const h of data.history || []) {
      pool.push({
        badge: "Riwayat",
        title: h.title || h.url,
        sub: h.url,
        cmd: { type: "navigate", input: h.url },
      });
    }

    const input = document.createElement("input");
    input.type = "text";
    input.className = "palette-input";
    input.placeholder = "Cari tab, riwayat, bookmark, workspace, atau aksi...";
    const listEl = el("div", "palette-list");
    let visible = [];
    let selectedIdx = 0;

    const runItem = (item) => {
      if (!item) return;
      send(item.cmd);
      send({ type: "hide_popover" });
    };

    const redraw = () => {
      const q = input.value.trim().toLowerCase();
      visible = pool
        .filter((it) => {
          if (!q) return true;
          return (
            it.title.toLowerCase().includes(q) ||
            it.sub.toLowerCase().includes(q) ||
            it.badge.toLowerCase().includes(q)
          );
        })
        .slice(0, 24);
      if (selectedIdx >= visible.length) selectedIdx = 0;
      if (visible.length === 0) {
        listEl.replaceChildren(el("div", "empty-note", "Tidak ada hasil yang cocok."));
        return;
      }
      const frag = document.createDocumentFragment();
      visible.forEach((it, idx) => {
        const btn = el("button", `row-item palette-row${idx === selectedIdx ? " is-selected" : ""}`);
        btn.type = "button";
        const main = el("div", "row-main");
        main.appendChild(el("div", "row-title", it.title));
        main.appendChild(el("div", "row-meta", it.sub));
        btn.appendChild(main);
        btn.appendChild(el("span", "row-badge", it.badge));
        btn.addEventListener("mouseenter", () => {
          selectedIdx = idx;
          listEl.querySelectorAll(".palette-row").forEach((n, i) => n.classList.toggle("is-selected", i === idx));
        });
        btn.addEventListener("click", () => runItem(it));
        frag.appendChild(btn);
      });
      listEl.replaceChildren(frag);
    };

    input.addEventListener("input", () => {
      selectedIdx = 0;
      redraw();
    });
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "ArrowDown") {
        ev.preventDefault();
        if (visible.length > 0) {
          selectedIdx = (selectedIdx + 1) % visible.length;
          redraw();
        }
      } else if (ev.key === "ArrowUp") {
        ev.preventDefault();
        if (visible.length > 0) {
          selectedIdx = (selectedIdx - 1 + visible.length) % visible.length;
          redraw();
        }
      } else if (ev.key === "Enter") {
        ev.preventDefault();
        runItem(visible[selectedIdx]);
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        send({ type: "hide_popover" });
      }
    });

    root.replaceChildren(input, listEl);
    redraw();
    setTimeout(() => input.focus(), 20);
  };

  const renderPermission = (data) => {
    const frag = document.createDocumentFragment();
    const head = el("div", "tabcard-head");
    head.appendChild(el("h2", "panel-title", `Izin ${data.label || "situs"}`));
    head.appendChild(el("p", "panel-subtitle", `${data.host || "Situs ini"} meminta akses ${(data.label || "izin").toLowerCase()}.`));
    frag.appendChild(head);

    const rememberLabel = el("label", "perm-remember");
    const chk = document.createElement("input");
    chk.type = "checkbox";
    chk.checked = true;
    rememberLabel.append(chk, document.createTextNode("Ingat keputusan untuk situs ini"));
    frag.appendChild(rememberLabel);

    const actions = el("div", "perm-actions");
    const denyBtn = el("button", "secondary-btn", "Tolak");
    denyBtn.type = "button";
    denyBtn.addEventListener("click", () => {
      send({ type: "respond_permission", id: data.id, allow: false, remember: chk.checked });
    });
    const allowBtn = el("button", "perm-allow-btn", "Izinkan");
    allowBtn.type = "button";
    allowBtn.addEventListener("click", () => {
      send({ type: "respond_permission", id: data.id, allow: true, remember: chk.checked });
    });
    actions.append(denyBtn, allowBtn);
    frag.appendChild(actions);
    root.replaceChildren(frag);
  };

  const makeProfileAvatar = (sizeClass, p) => {
    const wrap = el("div", `prof-avatar ${sizeClass} color-${p.color || "blue"}`);
    if (p.avatar && p.avatar.startsWith("data:image/")) {
      const img = document.createElement("img");
      img.src = p.avatar;
      img.alt = "";
      wrap.appendChild(img);
    } else {
      wrap.textContent = (p.name || "P").trim().charAt(0).toUpperCase() || "P";
    }
    return wrap;
  };

  const renderProfiles = (data) => {
    const frag = document.createDocumentFragment();
    const profiles = Array.isArray(data.profiles) ? data.profiles : [];
    const activeId = data.active_profile_id || "default";
    const active = profiles.find((p) => p.id === activeId) || { id: activeId, name: "Default", color: "blue" };

    const hero = el("div", "prof-pop-hero");
    hero.appendChild(makeProfileAvatar("lg", active));
    hero.appendChild(el("div", "prof-pop-name", active.name || "Default"));
    hero.appendChild(el("div", "prof-pop-sub", active.email || "Login Google untuk sinkron nama & foto"));
    frag.appendChild(hero);

    const list = el("div", "list-group");
    const others = profiles.filter((p) => p.id !== activeId);
    if (others.length > 0) {
      list.appendChild(el("div", "section-label", "Profil lainnya"));
      for (const p of others) {
        const btn = el("button", "row-item");
        btn.type = "button";
        btn.appendChild(makeProfileAvatar("sm", p));
        const main = el("div", "row-main");
        main.appendChild(el("div", "row-title", p.name));
        if (p.email) main.appendChild(el("div", "row-meta", p.email));
        btn.appendChild(main);
        btn.addEventListener("click", () => {
          send({ type: "launch_profile", id: p.id });
          send({ type: "hide_popover" });
        });
        list.appendChild(btn);
      }
      list.appendChild(el("div", "divider"));
    }

    const addBtn = el("button", "row-item");
    addBtn.type = "button";
    addBtn.appendChild(el("span", "row-title", "+ Tambah profil"));
    addBtn.addEventListener("click", () => {
      send({ type: "quick_create_profile" });
      send({ type: "hide_popover" });
    });
    list.appendChild(addBtn);

    const manageBtn = el("button", "row-item");
    manageBtn.type = "button";
    manageBtn.appendChild(el("span", "row-title", "Buka semua profil"));
    manageBtn.addEventListener("click", () => {
      send({ type: "open_internal", page: "profiles", new_tab: true });
      send({ type: "hide_popover" });
    });
    list.appendChild(manageBtn);

    frag.appendChild(list);
    root.replaceChildren(frag);
  };

  const renderTabSearch = (data) => {
    const input = document.createElement("input");
    input.type = "text";
    input.className = "palette-input";
    input.placeholder = "Cari tab terbuka atau baru ditutup...";
    const listEl = el("div", "palette-list");
    let visibleOpen = [];
    let selectedIdx = 0;

    const redraw = () => {
      const q = input.value.trim().toLowerCase();
      const openTabs = (data.tabs || []).filter((t) => {
        if (!q) return true;
        return (t.title || "").toLowerCase().includes(q) || (t.url || "").toLowerCase().includes(q);
      });
      const closedTabs = (data.closed_tabs || []).filter((c) => {
        if (!q) return true;
        return (c.url || "").toLowerCase().includes(q);
      });
      visibleOpen = openTabs;
      if (selectedIdx >= visibleOpen.length) selectedIdx = 0;

      const frag = document.createDocumentFragment();
      if (openTabs.length > 0) {
        frag.appendChild(el("div", "section-label", `Tab terbuka (${openTabs.length})`));
        openTabs.forEach((t, idx) => {
          const wrap = el("div", "ts-row");
          const btn = el("button", `row-item palette-row${idx === selectedIdx ? " is-selected" : ""}`);
          btn.type = "button";
          btn.appendChild(createKindIcon({ favicon: t.favicon, kind: "url" }));
          const main = el("div", "row-main");
          main.appendChild(el("div", "row-title", t.title || t.display_url || "Tab"));
          main.appendChild(el("div", "row-meta", t.display_url || ""));
          btn.appendChild(main);
          if (t.active) btn.appendChild(el("span", "row-badge", "Aktif"));
          btn.addEventListener("click", () => {
            send({ type: "switch_tab", id: t.id });
            send({ type: "hide_popover" });
          });
          const closeBtn = el("button", "ts-close-btn", "x");
          closeBtn.type = "button";
          closeBtn.title = "Tutup tab";
          closeBtn.setAttribute("aria-label", `Tutup ${t.title || "tab"}`);
          closeBtn.addEventListener("click", (ev) => {
            ev.stopPropagation();
            send({ type: "close_tab", id: t.id });
            data.tabs = (data.tabs || []).filter((x) => x.id !== t.id);
            redraw();
          });
          wrap.append(btn, closeBtn);
          frag.appendChild(wrap);
        });
      }
      if (closedTabs.length > 0) {
        frag.appendChild(el("div", "section-label", "Baru saja ditutup"));
        for (const c of closedTabs) {
          const btn = el("button", "row-item");
          btn.type = "button";
          const main = el("div", "row-main");
          main.appendChild(el("div", "row-title", c.display_url || c.url));
          main.appendChild(el("div", "row-meta", c.is_private ? "Tab privat" : "Buka lagi di tab baru"));
          btn.appendChild(main);
          btn.addEventListener("click", () => {
            send({ type: "navigate", input: c.url, new_tab: true });
            send({ type: "hide_popover" });
          });
          frag.appendChild(btn);
        }
      }
      if (openTabs.length === 0 && closedTabs.length === 0) {
        frag.appendChild(el("div", "empty-note", "Tidak ada tab yang cocok dengan pencarian."));
      }
      listEl.replaceChildren(frag);
    };

    input.addEventListener("input", () => {
      selectedIdx = 0;
      redraw();
    });
    input.addEventListener("keydown", (ev) => {
      if (ev.key === "ArrowDown" && visibleOpen.length > 0) {
        ev.preventDefault();
        selectedIdx = (selectedIdx + 1) % visibleOpen.length;
        redraw();
      } else if (ev.key === "ArrowUp" && visibleOpen.length > 0) {
        ev.preventDefault();
        selectedIdx = (selectedIdx - 1 + visibleOpen.length) % visibleOpen.length;
        redraw();
      } else if (ev.key === "Enter" && visibleOpen[selectedIdx]) {
        ev.preventDefault();
        send({ type: "switch_tab", id: visibleOpen[selectedIdx].id });
        send({ type: "hide_popover" });
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        send({ type: "hide_popover" });
      }
    });

    root.replaceChildren(input, listEl);
    redraw();
    setTimeout(() => input.focus(), 20);
  };

  let isDraggingMediaVol = false;
  const mediaVolTimers = new Map();

  const renderMedia = (data) => {
    if (isDraggingMediaVol) return;
    const frag = document.createDocumentFragment();
    const header = el("div", "panel-header");
    header.appendChild(el("h2", "panel-title", "Kontrol Media & Volume"));
    frag.appendChild(header);

    const items = Array.isArray(data.items) ? data.items : [];
    if (items.length === 0) {
      frag.appendChild(el("div", "empty-note", "Tidak ada tab yang sedang memutar audio atau video."));
      root.replaceChildren(frag);
      return;
    }

    const list = el("div", "list-group");
    for (const m of items) {
      const card = el("div", "media-card media-card-col");
      const top = el("div", "media-card-top");
      top.appendChild(createKindIcon({ favicon: m.favicon, kind: "url" }));
      const main = el("div", "row-main");
      main.appendChild(el("div", "row-title", m.title || m.display_url || "Media"));
      main.appendChild(
        el("div", "row-meta", m.muted ? "Dibisukan" : m.playing_audio ? "Sedang memutar" : "Dijeda")
      );
      const acts = el("div", "media-card-actions");
      const ppBtn = el("button", "ext-pop-mini-btn", m.playing_audio ? "Jeda" : "Putar");
      ppBtn.type = "button";
      ppBtn.addEventListener("click", () => send({ type: "toggle_media_playback", id: m.id }));
      const muteBtn = el("button", "ext-pop-mini-btn", m.muted ? "Suara" : "Bisu");
      muteBtn.type = "button";
      muteBtn.addEventListener("click", () => send({ type: "toggle_mute_tab", id: m.id }));
      const goBtn = el("button", "ext-pop-mini-btn", "Buka");
      goBtn.type = "button";
      goBtn.addEventListener("click", () => {
        send({ type: "switch_tab", id: m.id });
        send({ type: "hide_popover" });
      });
      acts.append(ppBtn, muteBtn, goBtn);
      top.append(main, acts);

      const volRow = el("div", "media-vol-row");
      const volLabel = el("span", "media-vol-label", "Vol");
      const slider = document.createElement("input");
      slider.type = "range";
      slider.className = "media-vol-slider";
      slider.min = "0";
      slider.max = "100";
      const curVol = typeof m.volume === "number" ? Math.max(0, Math.min(100, m.volume)) : 100;
      slider.value = String(curVol);
      slider.setAttribute("aria-label", `Volume ${m.title || "tab"}`);
      const volVal = el("span", "media-vol-val tabular", `${curVol}%`);

      slider.addEventListener("pointerdown", () => {
        isDraggingMediaVol = true;
      });
      const finishDrag = () => {
        isDraggingMediaVol = false;
      };
      slider.addEventListener("pointerup", finishDrag);
      slider.addEventListener("pointercancel", finishDrag);
      slider.addEventListener("change", () => {
        isDraggingMediaVol = false;
        const v = Number(slider.value) || 0;
        volVal.textContent = `${v}%`;
        send({ type: "set_tab_volume", id: m.id, volume: v });
      });
      slider.addEventListener("input", () => {
        const v = Number(slider.value) || 0;
        volVal.textContent = `${v}%`;
        const prev = mediaVolTimers.get(m.id);
        if (prev) clearTimeout(prev);
        mediaVolTimers.set(
          m.id,
          setTimeout(() => {
            send({ type: "set_tab_volume", id: m.id, volume: v });
            mediaVolTimers.delete(m.id);
          }, 45)
        );
      });

      volRow.append(volLabel, slider, volVal);
      card.append(top, volRow);
      list.appendChild(card);
    }
    frag.appendChild(list);
    root.replaceChildren(frag);
  };

  let readingShowAll = false;

  const renderReadingList = (data) => {
    const frag = document.createDocumentFragment();
    const header = el("div", "panel-header");
    header.appendChild(el("h2", "panel-title", "Daftar Baca"));
    if (data.active_page && !data.active_page.saved) {
      const saveBtn = el("button", "perm-allow-btn", "+ Simpan");
      saveBtn.type = "button";
      saveBtn.addEventListener("click", () => {
        send({
          type: "add_reading_item",
          title: data.active_page.title || data.active_page.url,
          url: data.active_page.url,
        });
      });
      header.appendChild(saveBtn);
    }
    frag.appendChild(header);

    const filters = el("div", "rl-filters");
    const fUnread = el("button", `ext-pop-mini-btn${!readingShowAll ? " is-active" : ""}`, "Belum dibaca");
    fUnread.type = "button";
    fUnread.addEventListener("click", () => {
      readingShowAll = false;
      renderReadingList(data);
    });
    const fAll = el("button", `ext-pop-mini-btn${readingShowAll ? " is-active" : ""}`, "Semua");
    fAll.type = "button";
    fAll.addEventListener("click", () => {
      readingShowAll = true;
      renderReadingList(data);
    });
    filters.append(fUnread, fAll);
    frag.appendChild(filters);

    const all = Array.isArray(data.items) ? data.items : [];
    const items = readingShowAll ? all : all.filter((it) => !it.read);
    const list = el("div", "rl-list");
    if (items.length === 0) {
      list.appendChild(
        el(
          "div",
          "empty-note",
          readingShowAll
            ? "Belum ada artikel tersimpan. Buka halaman web lalu klik + Simpan."
            : "Tidak ada artikel yang belum dibaca."
        )
      );
    } else {
      for (const it of items) {
        const row = el("div", `rl-item${it.read ? " is-read" : ""}`);
        const main = el("div", "row-main");
        const titleBtn = el("button", "row-item");
        titleBtn.type = "button";
        const inner = el("div", "row-main");
        inner.appendChild(el("div", "row-title", it.title || it.url));
        let host = it.url;
        try { host = new URL(it.url).hostname; } catch {}
        inner.appendChild(el("div", "row-meta", host));
        titleBtn.appendChild(inner);
        titleBtn.addEventListener("click", () => {
          send({ type: "navigate", input: it.url, new_tab: true });
          send({ type: "hide_popover" });
        });
        main.appendChild(titleBtn);

        const doneBtn = el("button", "ext-pop-mini-btn", it.read ? "Batal" : "Selesai");
        doneBtn.type = "button";
        doneBtn.addEventListener("click", () => send({ type: "toggle_reading_read", id: it.id }));
        const delBtn = el("button", "ext-pop-mini-btn danger", "Hapus");
        delBtn.type = "button";
        delBtn.addEventListener("click", () => send({ type: "remove_reading_item", id: it.id }));
        row.append(main, doneBtn, delBtn);
        list.appendChild(row);
      }
    }
    frag.appendChild(list);
    root.replaceChildren(frag);
  };

  let notesSaveTimer = null;

  const renderNotes = (data) => {
    const frag = document.createDocumentFragment();
    const header = el("div", "panel-header");
    header.appendChild(el("h2", "panel-title", "Catatan Cepat"));
    const copyBtn = el("button", "secondary-btn", "Salin");
    copyBtn.type = "button";
    header.appendChild(copyBtn);
    frag.appendChild(header);

    const ta = document.createElement("textarea");
    ta.className = "notes-textarea";
    ta.placeholder = "Tulis catatan cepat... otomatis tersimpan lokal per profil.";
    ta.value = data.text || "";

    const footer = el("div", "notes-footer");
    const statusEl = el("span", "", "Tersimpan otomatis");
    const countEl = el("span", "tabular", `${ta.value.length} karakter`);
    footer.append(statusEl, countEl);

    ta.addEventListener("input", () => {
      countEl.textContent = `${ta.value.length} karakter`;
      statusEl.textContent = "Menyimpan...";
      if (notesSaveTimer) clearTimeout(notesSaveTimer);
      notesSaveTimer = setTimeout(() => {
        send({ type: "save_notes", text: ta.value });
        statusEl.textContent = "Tersimpan otomatis";
      }, 300);
    });
    copyBtn.addEventListener("click", () => {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(ta.value).then(() => {
          statusEl.textContent = "Disalin ke clipboard";
        }).catch(() => {});
      }
    });

    frag.append(ta, footer);
    root.replaceChildren(frag);
    setTimeout(() => ta.focus(), 20);
  };

  window.__aegisPopover = (payload) => {
    if (!payload) return;
    document.documentElement.dataset.theme = payload.theme_resolved || "light";
    root.scrollTop = 0;
    const isFind = payload.kind === "find";
    root.classList.toggle("is-tabcard", payload.kind === "tabcard");
    root.classList.toggle("is-sidebar-add", payload.kind === "sidebar_add");
    root.classList.toggle("is-find", isFind);
    root.classList.toggle("is-palette", payload.kind === "palette");
    root.classList.toggle("is-permission", payload.kind === "permission");
    root.classList.toggle("is-tabsearch", payload.kind === "tab_search");
    root.classList.toggle("is-readinglist", payload.kind === "reading_list");
    root.classList.toggle("is-notes", payload.kind === "notes");
    if (!isFind) {
      findInputRef = null;
      findCountRef = null;
    }
    if (payload.kind === "omnibox") renderOmnibox(payload);
    else if (payload.kind === "shields") renderShields(payload.shields || {});
    else if (payload.kind === "downloads") renderDownloads(payload);
    else if (payload.kind === "extensions") renderExtensions(payload);
    else if (payload.kind === "menu") renderMenu(payload);
    else if (payload.kind === "tabcard") renderTabCard(payload);
    else if (payload.kind === "sidebar_add") renderSidebarAdd(payload);
    else if (payload.kind === "find") renderFind(payload);
    else if (payload.kind === "tabmenu") renderTabMenu(payload);
    else if (payload.kind === "palette") renderPalette(payload);
    else if (payload.kind === "permission") renderPermission(payload);
    else if (payload.kind === "profiles") renderProfiles(payload);
    else if (payload.kind === "tab_search") renderTabSearch(payload);
    else if (payload.kind === "media") renderMedia(payload);
    else if (payload.kind === "reading_list") renderReadingList(payload);
    else if (payload.kind === "notes") renderNotes(payload);
  };

  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      send({ type: "hide_popover" });
    }
  });

  send({ type: "popover_ready" });
})();
