(() => {
  "use strict";

  const page = document.body.dataset.page || "newtab";

  const send = (payload) => {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  };

  const el = (tag, className, text) => {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  };

  const formatTime = (secs) => {
    if (!secs) return "";
    try {
      return new Date(secs * 1000).toLocaleString("id-ID", {
        dateStyle: "medium",
        timeStyle: "short",
      });
    } catch {
      return "";
    }
  };

  let latestData = null;

  document.querySelectorAll("[data-page-link]").forEach((anchor) => {
    anchor.addEventListener("click", (ev) => {
      ev.preventDefault();
      send({ type: "open_internal", page: anchor.dataset.pageLink, new_tab: false });
    });
  });

  const extractHost = (raw) => {
    try {
      return new URL(raw).hostname.toLowerCase();
    } catch {
      return "";
    }
  };

  const makeGlobeSvg = () => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    const c = document.createElementNS(ns, "circle");
    c.setAttribute("cx", "8");
    c.setAttribute("cy", "8");
    c.setAttribute("r", "5.3");
    c.setAttribute("fill", "none");
    c.setAttribute("stroke", "currentColor");
    c.setAttribute("stroke-width", "1.3");
    svg.appendChild(c);
    return svg;
  };

  const makeFaviconBox = (className, url, favicons, imgClass) => {
    const wrap = el("span", className);
    const host = extractHost(url);
    const src = host && favicons ? favicons[host] : null;
    if (src && src.startsWith("data:image/png;base64,")) {
      const img = document.createElement("img");
      img.className = imgClass;
      img.src = src;
      img.alt = "";
      wrap.appendChild(img);
    } else {
      wrap.appendChild(makeGlobeSvg());
    }
    return wrap;
  };

  let ntpShortcutPage = 0;

  const niceSiteName = (url, rawTitle) => {
    const host = extractHost(url);
    if (host) {
      if (host.includes("youtube.com")) return "YouTube";
      if (host === "search.brave.com") return "Brave Search";
      if (host.includes("github.com")) return "GitHub";
      if (host.includes("google.com")) return "Google";
      const clean = host.replace(/^www\./, "").split(".")[0];
      if (clean) return clean.charAt(0).toUpperCase() + clean.slice(1);
    }
    return rawTitle || url;
  };

  const collectNtpShortcuts = (data) => {
    const out = [];
    const seenHosts = new Set();
    const push = (title, url, isInternal, dedupKey) => {
      if (!url || seenHosts.has(dedupKey)) return;
      seenHosts.add(dedupKey);
      out.push({ title, url, isInternal });
    };
    for (const bm of data.bookmarks || []) {
      const host = extractHost(bm.url);
      push(bm.title || niceSiteName(bm.url, bm.title), bm.url, false, host || bm.url);
    }
    // Sort history by visit_count desc so most-visited unique sites appear cleanly.
    const topHist = (data.history || []).slice().sort((a, b) => (b.visit_count || 0) - (a.visit_count || 0));
    for (const h of topHist) {
      if (out.length >= 14) break;
      const host = extractHost(h.url);
      if (!host || host === "search.brave.com" || host === "duckduckgo.com") continue;
      const originUrl = `https://${host}/`;
      push(niceSiteName(h.url, h.title), originUrl, false, host);
    }
    // Fill remaining top slots cleanly with real internal destinations.
    const defaults = [
      ["Bookmark", "mybrowser://bookmarks"],
      ["Riwayat", "mybrowser://history"],
      ["Unduhan", "mybrowser://downloads"],
      ["Pengaturan", "mybrowser://settings"],
    ];
    for (const [label, url] of defaults) {
      if (out.length >= 7) break;
      push(label, url, true, url);
    }
    return out.slice(0, 14);
  };

  const renderNewTab = (data) => {
    const blocked = document.getElementById("stat-blocked");
    const bmCount = document.getElementById("stat-bookmarks");
    const histCount = document.getElementById("stat-history");
    const shields = document.getElementById("stat-shields");
    const filterLine = document.getElementById("ntp-filter-line");
    const engineLine = document.getElementById("ntp-engine-line");

    if (blocked) blocked.textContent = Number(data.total_blocked_lifetime || 0).toLocaleString("id-ID");
    if (bmCount) bmCount.textContent = Number((data.bookmarks || []).length).toLocaleString("id-ID");
    if (histCount) histCount.textContent = Number((data.history || []).length).toLocaleString("id-ID");
    if (shields) {
      shields.textContent = data.settings && data.settings.shields_enabled ? "Aktif" : "Nonaktif";
    }
    if (filterLine) {
      filterLine.textContent = data.filter_status || "Ruleset lokal aktif";
    }
    if (engineLine) {
      engineLine.textContent = `Pencarian: ${data.search_engine_label || "Google"}`;
    }

    const row = document.getElementById("ntp-shortcuts");
    const dots = document.getElementById("ntp-dots");
    if (!row || !dots) return;

    const all = collectNtpShortcuts(data);
    const pageSize = 7;
    const totalPages = Math.max(1, Math.ceil(all.length / pageSize));
    if (ntpShortcutPage >= totalPages) ntpShortcutPage = 0;

    const slice = all.slice(ntpShortcutPage * pageSize, (ntpShortcutPage + 1) * pageSize);
    const favicons = data.favicons || {};
    const frag = document.createDocumentFragment();
    for (const item of slice) {
      const a = el("a", "ntp-tile");
      a.href = item.url;
      a.title = item.title;
      const box = el("span", "ntp-tile-box");
      if (item.isInternal) {
        const img = document.createElement("img");
        img.src = "logo.png";
        img.alt = "";
        box.appendChild(img);
      } else {
        const host = extractHost(item.url);
        const fav = host ? favicons[host] : null;
        if (fav && fav.startsWith("data:image/png;base64,")) {
          const img = document.createElement("img");
          img.src = fav;
          img.alt = "";
          box.appendChild(img);
        } else {
          box.textContent = (item.title || "?").charAt(0).toUpperCase();
        }
      }
      a.appendChild(box);
      a.appendChild(el("span", "ntp-tile-label", item.title));
      a.addEventListener("click", (ev) => {
        ev.preventDefault();
        if (item.isInternal) {
          const slug = item.url.replace("mybrowser://", "");
          send({ type: "open_internal", page: slug, new_tab: false });
        } else {
          send({ type: "navigate", input: item.url });
        }
      });
      frag.appendChild(a);
    }
    row.replaceChildren(frag);

    dots.classList.toggle("hidden", totalPages <= 1);
    if (totalPages > 1) {
      const dFrag = document.createDocumentFragment();
      for (let i = 0; i < totalPages; i++) {
        const dot = el("button", `ntp-dot${i === ntpShortcutPage ? " active" : ""}`);
        dot.type = "button";
        dot.setAttribute("role", "tab");
        dot.setAttribute("aria-selected", String(i === ntpShortcutPage));
        dot.setAttribute("aria-label", `Halaman pintasan ${i + 1}`);
        dot.addEventListener("click", () => {
          ntpShortcutPage = i;
          renderNewTab(data);
        });
        dFrag.appendChild(dot);
      }
      dots.replaceChildren(dFrag);
    }
  };

  const renderBookmarks = (data) => {
    const list = document.getElementById("bookmarks-list");
    const filterInput = document.getElementById("bm-filter");
    if (!list) return;
    const q = (filterInput ? filterInput.value : "").trim().toLowerCase();
    const items = (data.bookmarks || []).filter((b) => {
      if (!q) return true;
      return (b.title || "").toLowerCase().includes(q) || (b.url || "").toLowerCase().includes(q);
    });

    if (items.length === 0) {
      list.replaceChildren(
        el(
          "div",
          "state-box",
          q
            ? "Tidak ada bookmark yang cocok dengan pencarian Anda."
            : "Belum ada bookmark. Tambahkan lewat formulir di atas atau tekan Ctrl+D saat membuka situs."
        )
      );
      return;
    }

    const favicons = data.favicons || {};
    const frag = document.createDocumentFragment();
    for (const bm of items) {
      const row = el("div", "record-row");
      row.appendChild(makeFaviconBox("record-favicon", bm.url, favicons, ""));
      const main = el("div", "record-main");
      const link = el("a", "record-link", bm.title || bm.url);
      link.href = bm.url;
      link.addEventListener("click", (ev) => {
        ev.preventDefault();
        send({ type: "navigate", input: bm.url });
      });
      main.appendChild(link);
      main.appendChild(el("span", "record-meta", bm.url));

      const actions = el("div", "record-actions");
      const openBtn = el("button", "row-btn", "Tab baru");
      openBtn.type = "button";
      openBtn.addEventListener("click", () => send({ type: "navigate", input: bm.url, new_tab: true }));

      const delBtn = el("button", "row-btn", "Hapus");
      delBtn.type = "button";
      delBtn.addEventListener("click", () => send({ type: "remove_bookmark", url: bm.url }));

      actions.appendChild(openBtn);
      actions.appendChild(delBtn);
      row.appendChild(main);
      row.appendChild(actions);
      frag.appendChild(row);
    }
    list.replaceChildren(frag);
  };

  const renderHistory = (data) => {
    const list = document.getElementById("history-list");
    const filterInput = document.getElementById("history-filter");
    if (!list) return;
    const q = (filterInput ? filterInput.value : "").trim().toLowerCase();
    const items = (data.history || []).filter((h) => {
      if (!q) return true;
      return (h.title || "").toLowerCase().includes(q) || (h.url || "").toLowerCase().includes(q);
    });

    if (items.length === 0) {
      list.replaceChildren(
        el(
          "div",
          "state-box",
          q
            ? "Tidak ada riwayat yang cocok dengan kata kunci tersebut."
            : "Riwayat masih kosong. Kunjungi situs di tab biasa untuk mencatatnya di sini."
        )
      );
      return;
    }

    const favicons = data.favicons || {};
    const frag = document.createDocumentFragment();
    for (const entry of items) {
      const row = el("div", "record-row");
      row.appendChild(makeFaviconBox("record-favicon", entry.url, favicons, ""));
      const main = el("div", "record-main");
      const link = el("a", "record-link", entry.title || entry.url);
      link.href = entry.url;
      link.addEventListener("click", (ev) => {
        ev.preventDefault();
        send({ type: "navigate", input: entry.url });
      });
      main.appendChild(link);
      const when = formatTime(entry.last_visited);
      main.appendChild(
        el("span", "record-meta", `${entry.url} | ${entry.visit_count}x kunjungan${when ? " | " + when : ""}`)
      );

      const actions = el("div", "record-actions");
      const delBtn = el("button", "row-btn", "Hapus");
      delBtn.type = "button";
      delBtn.addEventListener("click", () => send({ type: "delete_history_item", url: entry.url }));
      actions.appendChild(delBtn);

      row.appendChild(main);
      row.appendChild(actions);
      frag.appendChild(row);
    }
    list.replaceChildren(frag);
  };

  const renderDownloads = (data) => {
    const list = document.getElementById("downloads-list");
    if (!list) return;
    const items = data.downloads || [];
    if (items.length === 0) {
      list.replaceChildren(
        el(
          "div",
          "state-box",
          "Belum ada unduhan. File yang Anda unduh dari browser akan tercatat di sini."
        )
      );
      return;
    }

    const labels = {
      in_progress: "Mengunduh",
      completed: "Selesai",
      failed: "Gagal",
    };

    const frag = document.createDocumentFragment();
    for (const d of items) {
      const row = el("div", "record-row");
      const main = el("div", "record-main");
      main.appendChild(el("div", "record-link", d.filename));
      main.appendChild(
        el(
          "div",
          "record-meta",
          `${labels[d.status] || d.status} | ${d.path || d.url}`
        )
      );

      const actions = el("div", "record-actions");
      if (d.status === "completed") {
        const openBtn = el("button", "row-btn", "Buka");
        openBtn.type = "button";
        openBtn.addEventListener("click", () => send({ type: "open_download", id: d.id }));
        actions.appendChild(openBtn);
      }
      const revealBtn = el("button", "row-btn", "Tampilkan di folder");
      revealBtn.type = "button";
      revealBtn.addEventListener("click", () => send({ type: "reveal_download", id: d.id }));
      actions.appendChild(revealBtn);

      row.appendChild(main);
      row.appendChild(actions);
      frag.appendChild(row);
    }
    list.replaceChildren(frag);
  };

  const renderSettings = (data) => {
    const s = data.settings || {};
    const setVal = (id, v) => {
      const node = document.getElementById(id);
      if (node) node.value = v;
    };
    const setChecked = (id, v) => {
      const node = document.getElementById(id);
      if (node) node.checked = Boolean(v);
    };
    setVal("opt-theme", s.theme || "system");
    setVal("opt-search", s.search_engine || "google");
    setVal("opt-dns-provider", s.dns_provider || "system");
    setVal("opt-dns-mode", s.dns_mode || "automatic");
    const dnsCustomWrap = document.getElementById("dns-custom-wrap");
    if (dnsCustomWrap) {
      dnsCustomWrap.classList.toggle("hidden", (s.dns_provider || "system") !== "custom");
    }
    const dnsCustomInput = document.getElementById("opt-dns-custom");
    if (dnsCustomInput && document.activeElement !== dnsCustomInput) {
      dnsCustomInput.value = s.dns_custom_url || "";
    }
    const dnsModeEl = document.getElementById("opt-dns-mode");
    if (dnsModeEl) {
      dnsModeEl.disabled = (s.dns_provider || "system") === "system";
    }
    const dnsStatus = document.getElementById("dns-status-text");
    if (dnsStatus) {
      dnsStatus.textContent =
        data.dns_feedback ||
        ((s.dns_provider || "system") === "system"
          ? "Memakai DNS bawaan Windows."
          : "Perubahan DNS diterapkan saat MyBrowser dimulai ulang.");
    }
    setChecked("opt-restore", s.restore_session);
    setChecked("opt-bm-bar", s.show_bookmarks_bar !== false);
    setChecked("opt-shields", s.shields_enabled);
    setChecked("opt-strip", s.tracker_param_stripping);
    setChecked("opt-https", s.https_upgrade);
    setChecked("opt-cosmetic", s.cosmetic_filtering);

    const customInput = document.getElementById("opt-custom-filter");
    if (customInput && document.activeElement !== customInput) {
      customInput.value = s.custom_filter_url || "";
    }

    const status = document.getElementById("filter-status-text");
    if (status) {
      const when = formatTime(data.last_filter_update);
      status.textContent = when
        ? `${data.filter_status} (terakhir: ${when})`
        : data.filter_status || "Aktif";
    }

    const disabledList = document.getElementById("disabled-hosts-list");
    if (disabledList) {
      const hosts = Array.isArray(s.disabled_hosts) ? s.disabled_hosts.slice().sort() : [];
      if (hosts.length === 0) {
        disabledList.replaceChildren(
          el("div", "state-box", "Tidak ada situs dalam daftar pengecualian.")
        );
      } else {
        const frag = document.createDocumentFragment();
        for (const host of hosts) {
          const row = el("div", "record-row");
          row.appendChild(el("div", "record-main", host));
          const info = el("span", "muted", "Nonaktifkan/aktifkan lewat ikon Shields saat membuka situs ini.");
          row.appendChild(info);
          frag.appendChild(row);
        }
        disabledList.replaceChildren(frag);
      }
    }
  };

  let extFilterQuery = "";
  const expandedExtIds = new Set();

  const makeExtPuzzleSvg = () => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    const path = document.createElementNS(ns, "path");
    path.setAttribute(
      "d",
      "M10 4a2 2 0 1 1 4 0v1h3a1 1 0 0 1 1 1v3h1a2 2 0 1 1 0 4h-1v3a1 1 0 0 1-1 1h-3v1a2 2 0 1 1-4 0v-1H7a1 1 0 0 1-1-1v-3H5a2 2 0 1 1 0-4h1V6a1 1 0 0 1 1-1h3V4z"
    );
    path.setAttribute("fill", "none");
    path.setAttribute("stroke", "currentColor");
    path.setAttribute("stroke-width", "1.6");
    path.setAttribute("stroke-linejoin", "round");
    svg.appendChild(path);
    return svg;
  };

  const renderExtensions = (data) => {
    const list = document.getElementById("extensions-list");
    const feedback = document.getElementById("ext-feedback");
    const countEl = document.getElementById("ext-count");
    const busy = Boolean(data.extension_busy);
    const btnStore = document.getElementById("btn-install-store");
    const btnUpdate = document.getElementById("btn-update-exts");
    if (btnStore) btnStore.disabled = busy;
    if (btnUpdate) btnUpdate.disabled = busy;

    if (feedback && typeof data.extension_feedback === "string") {
      feedback.textContent = data.extension_feedback;
    }
    if (!list) return;

    const allItems = Array.isArray(data.extensions) ? data.extensions : [];
    const q = extFilterQuery.trim().toLowerCase();
    const items = allItems.filter((ext) => {
      if (!q) return true;
      return (
        (ext.name || "").toLowerCase().includes(q) ||
        (ext.description || "").toLowerCase().includes(q) ||
        (ext.id || "").toLowerCase().includes(q) ||
        (ext.store_id || "").toLowerCase().includes(q)
      );
    });

    if (countEl) countEl.textContent = String(allItems.length);

    if (items.length === 0) {
      list.replaceChildren(
        el(
          "div",
          "state-box ext-empty",
          q
            ? "Tidak ada ekstensi yang cocok dengan pencarian Anda."
            : "Belum ada ekstensi terpasang. Tempel link Chrome Web Store di atas atau klik \"Muat unpacked\"."
        )
      );
      return;
    }

    const frag = document.createDocumentFragment();
    for (const ext of items) {
      const card = el("article", `ext-card${ext.enabled ? "" : " is-disabled"}`);

      const body = el("div", "ext-card-body");
      const iconBox = el("div", "ext-card-icon");
      if (ext.icon && ext.icon.startsWith("data:image/")) {
        const img = document.createElement("img");
        img.src = ext.icon;
        img.alt = "";
        iconBox.appendChild(img);
      } else {
        iconBox.appendChild(makeExtPuzzleSvg());
      }

      const info = el("div", "ext-card-info");
      const titleRow = el("div", "ext-card-title-row");
      titleRow.appendChild(el("h3", "ext-card-name", ext.name || ext.id));
      if (ext.version) {
        titleRow.appendChild(el("span", "ext-card-ver tabular", ext.version));
      }
      info.appendChild(titleRow);

      info.appendChild(
        el(
          "p",
          "ext-card-desc",
          ext.description || (ext.store_id ? "Ekstensi dari Chrome Web Store." : "Ekstensi unpacked lokal.")
        )
      );

      const metaRow = el("div", "ext-card-meta");
      metaRow.appendChild(el("span", "ext-id", `ID: ${ext.id}`));
      const tags = el("div", "ext-card-tags");
      tags.appendChild(
        el("span", "ext-tag", ext.store_id ? "Web Store" : "Unpacked")
      );
      if (ext.manifest_version) {
        tags.appendChild(el("span", "ext-tag", `MV${ext.manifest_version}`));
      }
      metaRow.appendChild(tags);
      info.appendChild(metaRow);

      body.appendChild(iconBox);
      body.appendChild(info);
      card.appendChild(body);

      if (expandedExtIds.has(ext.id)) {
        const details = el("div", "ext-card-details");
        if (ext.store_id) {
          const storeRow = el("div", "ext-detail-line");
          storeRow.appendChild(el("span", "muted", "Store ID: "));
          storeRow.appendChild(el("span", "ext-id", ext.store_id));
          details.appendChild(storeRow);
        }
        if (ext.folder) {
          const folderRow = el("div", "ext-detail-line");
          folderRow.appendChild(el("span", "muted", "Folder: "));
          const folderPath = el("span", "ext-detail-path", ext.folder);
          folderPath.title = ext.folder;
          folderRow.appendChild(folderPath);
          details.appendChild(folderRow);
        }
        const detailActions = el("div", "ext-detail-actions");
        if (ext.folder) {
          const openFolderBtn = el("button", "ext-pill-btn ext-pill-sm", "Buka folder");
          openFolderBtn.type = "button";
          openFolderBtn.addEventListener("click", () => {
            send({ type: "reveal_extension_folder", id: ext.id });
          });
          detailActions.appendChild(openFolderBtn);
        }
        if (ext.store_id) {
          const openStoreBtn = el("button", "ext-pill-btn ext-pill-sm", "Lihat di Web Store");
          openStoreBtn.type = "button";
          openStoreBtn.addEventListener("click", () => {
            send({
              type: "navigate",
              input: `https://chromewebstore.google.com/detail/${ext.store_id}`,
              new_tab: true,
            });
          });
          detailActions.appendChild(openStoreBtn);
        }
        if (detailActions.childNodes.length > 0) {
          details.appendChild(detailActions);
        }
        card.appendChild(details);
      }

      const footer = el("div", "ext-card-footer");
      const leftBtns = el("div", "ext-card-actions");

      const detailBtn = el(
        "button",
        "ext-pill-btn ext-pill-sm",
        expandedExtIds.has(ext.id) ? "Tutup detail" : "Detail"
      );
      detailBtn.type = "button";
      detailBtn.setAttribute("aria-expanded", String(expandedExtIds.has(ext.id)));
      detailBtn.addEventListener("click", () => {
        if (expandedExtIds.has(ext.id)) expandedExtIds.delete(ext.id);
        else expandedExtIds.add(ext.id);
        if (latestData) renderExtensions(latestData);
      });

      const delBtn = el("button", "ext-pill-btn ext-pill-sm ext-pill-danger", "Hapus");
      delBtn.type = "button";
      delBtn.addEventListener("click", () => {
        send({ type: "remove_extension", id: ext.id });
      });

      leftBtns.appendChild(detailBtn);
      leftBtns.appendChild(delBtn);

      const toggle = el("button", `ext-switch${ext.enabled ? " on" : ""}`);
      toggle.type = "button";
      toggle.setAttribute("role", "switch");
      toggle.setAttribute("aria-checked", String(Boolean(ext.enabled)));
      toggle.setAttribute(
        "aria-label",
        `${ext.enabled ? "Nonaktifkan" : "Aktifkan"} ${ext.name || ext.id}`
      );
      toggle.appendChild(el("span", "ext-switch-thumb"));
      toggle.addEventListener("click", () => {
        send({ type: "toggle_extension", id: ext.id, enabled: !ext.enabled });
      });

      footer.appendChild(leftBtns);
      footer.appendChild(toggle);
      card.appendChild(footer);
      frag.appendChild(card);
    }
    list.replaceChildren(frag);
  };

  window.__aegisPageData = (data) => {
    latestData = data;
    document.documentElement.dataset.theme = data.theme_resolved || "light";
    if (page === "newtab") renderNewTab(data);
    else if (page === "bookmarks") renderBookmarks(data);
    else if (page === "history") renderHistory(data);
    else if (page === "downloads") renderDownloads(data);
    else if (page === "extensions") renderExtensions(data);
    else if (page === "settings") renderSettings(data);
  };

  // Wire page-specific controls.
  if (page === "newtab") {
    const form = document.getElementById("newtab-search-form");
    const input = document.getElementById("newtab-search-input");
    if (form && input) {
      form.addEventListener("submit", (ev) => {
        ev.preventDefault();
        send({ type: "navigate", input: input.value });
      });
    }
    const gearBtn = document.getElementById("ntp-settings-btn");
    if (gearBtn) {
      gearBtn.addEventListener("click", () => {
        send({ type: "open_internal", page: "settings", new_tab: false });
      });
    }
    document.querySelectorAll("[data-open-page]").forEach((btn) => {
      btn.addEventListener("click", () => {
        send({ type: "open_internal", page: btn.dataset.openPage, new_tab: false });
      });
    });
    const newTabBtn = document.getElementById("ntp-new-tab-btn");
    if (newTabBtn) {
      newTabBtn.addEventListener("click", () => {
        send({ type: "new_tab" });
      });
    }
  } else if (page === "bookmarks") {
    const form = document.getElementById("add-bookmark-form");
    const titleEl = document.getElementById("bm-title");
    const urlEl = document.getElementById("bm-url");
    const feedback = document.getElementById("bm-feedback");
    const filter = document.getElementById("bm-filter");
    if (form && urlEl) {
      form.addEventListener("submit", (ev) => {
        ev.preventDefault();
        const url = urlEl.value.trim();
        if (!url) return;
        send({ type: "add_bookmark", title: titleEl ? titleEl.value.trim() : "", url });
        if (titleEl) titleEl.value = "";
        urlEl.value = "";
        if (feedback) feedback.textContent = "Bookmark ditambahkan.";
      });
    }
    if (filter) {
      filter.addEventListener("input", () => {
        if (latestData) renderBookmarks(latestData);
      });
    }
  } else if (page === "history") {
    const clearBtn = document.getElementById("btn-clear-history");
    const filter = document.getElementById("history-filter");
    if (clearBtn) {
      clearBtn.addEventListener("click", () => send({ type: "clear_history" }));
    }
    if (filter) {
      filter.addEventListener("input", () => {
        if (latestData) renderHistory(latestData);
      });
    }
  } else if (page === "downloads") {
    const clearBtn = document.getElementById("btn-clear-downloads");
    if (clearBtn) {
      clearBtn.addEventListener("click", () => send({ type: "clear_downloads" }));
    }
  } else if (page === "extensions") {
    const installBtn = document.getElementById("btn-install-ext");
    if (installBtn) {
      installBtn.addEventListener("click", () => send({ type: "install_extension_folder" }));
    }
    const updateBtn = document.getElementById("btn-update-exts");
    if (updateBtn) {
      updateBtn.addEventListener("click", () => send({ type: "update_extensions" }));
    }
    const storeForm = document.getElementById("ext-store-form");
    const storeInput = document.getElementById("ext-store-input");
    const storeSubmit = document.getElementById("btn-install-store");
    const submitStore = () => {
      if (!storeInput) return;
      const val = storeInput.value.trim();
      if (!val) {
        storeInput.focus();
        return;
      }
      send({ type: "install_extension_from_store", input: val });
      storeInput.value = "";
    };
    if (storeForm) {
      storeForm.addEventListener("submit", (ev) => {
        ev.preventDefault();
        submitStore();
      });
    }
    if (storeSubmit) {
      storeSubmit.addEventListener("click", submitStore);
    }
    const focusStoreBtn = document.getElementById("btn-focus-store");
    if (focusStoreBtn && storeInput) {
      focusStoreBtn.addEventListener("click", () => {
        storeInput.focus();
        storeInput.scrollIntoView({ behavior: "smooth", block: "center" });
      });
    }
    const searchInput = document.getElementById("ext-search");
    if (searchInput) {
      searchInput.addEventListener("input", () => {
        extFilterQuery = searchInput.value;
        if (latestData) renderExtensions(latestData);
      });
    }
    const openWebStore = (ev) => {
      if (ev) ev.preventDefault();
      send({ type: "navigate", input: "https://chromewebstore.google.com/", new_tab: true });
    };
    const topStoreBtn = document.getElementById("btn-ext-store-link-top");
    const sideStoreLink = document.getElementById("ext-store-side-link");
    const bannerStoreLink = document.getElementById("ext-store-banner-link");
    if (topStoreBtn) topStoreBtn.addEventListener("click", openWebStore);
    if (sideStoreLink) sideStoreLink.addEventListener("click", openWebStore);
    if (bannerStoreLink) bannerStoreLink.addEventListener("click", openWebStore);
  } else if (page === "settings") {
    const bindSelect = (id, key) => {
      const node = document.getElementById(id);
      if (node) {
        node.addEventListener("change", () => send({ type: "update_settings", [key]: node.value }));
      }
    };
    const bindCheck = (id, key) => {
      const node = document.getElementById(id);
      if (node) {
        node.addEventListener("change", () => send({ type: "update_settings", [key]: node.checked }));
      }
    };
    bindSelect("opt-theme", "theme");
    bindSelect("opt-search", "search_engine");
    bindSelect("opt-dns-provider", "dns_provider");
    bindSelect("opt-dns-mode", "dns_mode");
    bindCheck("opt-restore", "restore_session");
    const saveDnsBtn = document.getElementById("btn-save-dns");
    const dnsCustom = document.getElementById("opt-dns-custom");
    if (saveDnsBtn && dnsCustom) {
      saveDnsBtn.addEventListener("click", () => {
        send({ type: "update_settings", dns_provider: "custom", dns_custom_url: dnsCustom.value.trim() });
      });
    }
    bindCheck("opt-bm-bar", "show_bookmarks_bar");
    bindCheck("opt-shields", "shields_enabled");
    bindCheck("opt-strip", "tracker_param_stripping");
    bindCheck("opt-https", "https_upgrade");
    bindCheck("opt-cosmetic", "cosmetic_filtering");

    const saveFilterBtn = document.getElementById("btn-save-filter-url");
    const customFilter = document.getElementById("opt-custom-filter");
    if (saveFilterBtn && customFilter) {
      saveFilterBtn.addEventListener("click", () => {
        send({ type: "update_settings", custom_filter_url: customFilter.value.trim() });
      });
    }
    const refreshBtn = document.getElementById("btn-refresh-filters");
    if (refreshBtn) {
      refreshBtn.addEventListener("click", () => {
        const status = document.getElementById("filter-status-text");
        if (status) status.textContent = "Memperbarui daftar filter...";
        send({ type: "refresh_filter_lists" });
      });
    }
  }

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
      } else if (!ev.shiftKey && key === "l") {
        ev.preventDefault();
        send({ type: "focus_omnibox" });
      } else if (!ev.shiftKey && key === "r") {
        ev.preventDefault();
        send({ type: "reload" });
      } else if (!ev.shiftKey && key === "h") {
        ev.preventDefault();
        send({ type: "open_internal", page: "history", new_tab: true });
      } else if (!ev.shiftKey && key === "j") {
        ev.preventDefault();
        send({ type: "open_internal", page: "downloads", new_tab: true });
      }
    }
  });

  send({ type: "page_ready", page });
})();
