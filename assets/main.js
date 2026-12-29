// Polyfill for requestIdleCallback for Safari and unsupported browsers
if (typeof window.requestIdleCallback === "undefined") {
  window.requestIdleCallback = function (cb) {
    const start = Date.now();
    const idlePeriod = 50;
    return setTimeout(function () {
      cb({
        didTimeout: false,
        timeRemaining: function () {
          return Math.max(0, idlePeriod - (Date.now() - start));
        },
      });
    }, 1);
  };
  window.cancelIdleCallback = function (id) {
    clearTimeout(id);
  };
}

let pageController;

function beginPageLifecycle() {
  pageController?.abort();
  pageController = new AbortController();
  return pageController.signal;
}

function schedulePageTask(signal, callback, delay) {
  const timeout = setTimeout(callback, delay);
  signal.addEventListener("abort", () => clearTimeout(timeout), { once: true });
}

// Create mobile elements if they don't exist
function createMobileElements() {
  const mobileToggle = document.createElement("button");
  mobileToggle.className = "mobile-sidebar-toggle";
  mobileToggle.type = "button";
  mobileToggle.setAttribute("aria-label", "Open menu");
  mobileToggle.setAttribute("aria-controls", "mobile-sidebar");
  mobileToggle.setAttribute("aria-expanded", "false");
  mobileToggle.innerHTML = `
    <svg aria-hidden="true" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="20" height="20">
      <path d="M4 7h16M4 12h16M4 17h10"></path>
    </svg>
  `;

  const header = document.querySelector("header");
  if (header) {
    header.insertBefore(mobileToggle, header.firstChild);
  }

  const mobileBackdrop = document.createElement("div");
  mobileBackdrop.className = "mobile-sidebar-backdrop";
  mobileBackdrop.hidden = true;

  const mobileContainer = document.createElement("div");
  mobileContainer.id = "mobile-sidebar";
  mobileContainer.className = "mobile-sidebar-container";
  mobileContainer.setAttribute("role", "dialog");
  mobileContainer.setAttribute("aria-modal", "true");
  mobileContainer.setAttribute("aria-labelledby", "mobile-sidebar-title");
  mobileContainer.setAttribute("aria-hidden", "true");
  mobileContainer.inert = true;
  mobileContainer.innerHTML = `
    <div class="mobile-sidebar-header">
      <h2 id="mobile-sidebar-title">Menu</h2>
      <button type="button" class="mobile-sidebar-close" aria-label="Close menu">
        <svg aria-hidden="true" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="20" height="20">
          <path d="M6 6l12 12M18 6L6 18"></path>
        </svg>
      </button>
    </div>
    <nav class="mobile-sidebar-site-nav" aria-label="Site navigation"></nav>
    <div class="mobile-sidebar-content">
      <!-- Sidebar content will be cloned here -->
    </div>
  `;

  // Create mobile search popup
  const mobileSearchPopup = document.createElement("div");
  mobileSearchPopup.id = "mobile-search-popup";
  mobileSearchPopup.className = "mobile-search-popup";
  mobileSearchPopup.setAttribute("role", "dialog");
  mobileSearchPopup.setAttribute("aria-modal", "true");
  mobileSearchPopup.setAttribute("aria-label", "Search");
  mobileSearchPopup.innerHTML = `
    <div class="mobile-search-container" role="document">
      <div class="mobile-search-header">
        <input type="search" id="mobile-search-input" placeholder="Search…" aria-label="Search" autocomplete="off" />
        <button type="button" id="close-mobile-search" class="close-mobile-search" aria-label="Close search">
        <svg aria-hidden="true" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="20" height="20">
          <path d="M6 6l12 12M18 6L6 18"></path>
        </svg>
      </button>
      </div>
      <div id="mobile-search-results" class="mobile-search-results" role="region" aria-live="polite" aria-label="Search results"></div>
    </div>
  `;

  // Insert at end of body so it is not affected by .container flex or stacking context
  document.body.appendChild(mobileBackdrop);
  document.body.appendChild(mobileContainer);
  document.body.appendChild(mobileSearchPopup);
}

// Highlight search terms on target pages
function highlightTextInContent(container, terms, signal) {
  if (!container || !terms || terms.length === 0) return;

  // Create a case-insensitive regex pattern
  const pattern = terms
    .map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))
    .join("|");
  const regex = new RegExp(`(${pattern})`, "gi");

  // Elements to skip highlighting
  const skipTags = new Set(["SCRIPT", "STYLE", "CODE", "PRE", "MARK"]);

  function highlightNode(node) {
    if (node.nodeType === Node.TEXT_NODE) {
      // The capture group puts each match at an odd index.
      const parts = node.textContent.split(regex);
      if (parts.length === 1) return;
      node.replaceWith(
        ...parts.map((part, index) => {
          if (index % 2 === 0) return part;
          const mark = document.createElement("mark");
          mark.className = "search-highlight";
          mark.textContent = part;
          return mark;
        }),
      );
    } else if (
      node.nodeType === Node.ELEMENT_NODE &&
      !skipTags.has(node.tagName)
    ) {
      Array.from(node.childNodes).forEach(highlightNode);
    }
  }

  highlightNode(container);

  // The browser already scrolls to the section that a link selects.
  if (window.location.hash) return;

  // Scroll to first highlight after a brief delay
  schedulePageTask(
    signal,
    () => {
      const firstHighlight = container.querySelector(".search-highlight");
      if (firstHighlight) {
        firstHighlight.scrollIntoView({ block: "center" });
        firstHighlight.classList.add("search-highlight-active");
      }
    },
    100,
  );
}

// Initialize scroll spy
function initScrollSpy(signal) {
  const pageToc = document.querySelector(".page-toc");
  if (!pageToc) return;

  const tocLinks = pageToc.querySelectorAll(".page-toc-list a");
  const content = document.querySelector(".content");
  if (!tocLinks.length || !content) return;

  const headings = Array.from(
    content.querySelectorAll("h1[id], h2[id], h3[id]"),
  );

  if (!headings.length) return;

  // Build ordered (heading, tocLink) pairs. Using a queue per ID handles
  // duplicate heading text correctly: the first TOC link for a given href
  // is paired with the first heading carrying that ID in document order, the
  // second TOC link with the second heading, etc.
  const headingQueues = new Map();
  headings.forEach((h) => {
    if (!headingQueues.has(h.id)) headingQueues.set(h.id, []);
    headingQueues.get(h.id).push(h);
  });

  const pairs = [];
  tocLinks.forEach((link) => {
    const href = link.getAttribute("href");
    if (!href || !href.startsWith("#")) return;
    const id = href.slice(1);
    const queue = headingQueues.get(id);
    if (queue?.length) {
      pairs.push({ heading: queue.shift(), link });
    }
  });

  // Ensure pairs are sorted by document position in case the TOC order ever
  // diverges from heading order.
  pairs.sort(
    (a, b) => headings.indexOf(a.heading) - headings.indexOf(b.heading),
  );

  let activeLink = null;

  // Update active link based on scroll position
  function updateActiveLink() {
    const threshold = 120; // threshold from the top of the viewport

    let currentPair = null;

    // Find the last heading that is at or above the threshold
    for (const pair of pairs) {
      const rect = pair.heading.getBoundingClientRect();
      if (rect.top <= threshold) {
        currentPair = pair;
      }
    }

    // If no heading is above threshold, use first heading if it's in view
    if (!currentPair && pairs.length > 0) {
      const firstRect = pairs[0].heading.getBoundingClientRect();
      if (firstRect.top < window.innerHeight) {
        currentPair = pairs[0];
      }
    }

    // The last sections of a page can be too short to reach the threshold.
    const root = document.documentElement;
    if (
      window.scrollY > 0 &&
      window.scrollY + window.innerHeight >= root.scrollHeight - 2
    ) {
      const id = decodeURIComponent(window.location.hash.slice(1));
      const target = pairs.find(({ heading }) => heading.id === id);
      const isVisible = target?.heading.getBoundingClientRect().top >= 0;
      currentPair = isVisible ? target : pairs.at(-1);
    }

    const newLink = currentPair?.link ?? null;

    if (newLink !== activeLink) {
      if (activeLink) {
        activeLink.classList.remove("active");
      }
      if (newLink) {
        newLink.classList.add("active");
      }
      activeLink = newLink;
      moveMarker();
    }
  }

  const list = pageToc.querySelector(".page-toc-list");
  function moveMarker() {
    if (!activeLink) {
      list.style.removeProperty("--marker-height");
      return;
    }
    const top =
      activeLink.getBoundingClientRect().top -
      list.getBoundingClientRect().top;
    list.style.setProperty("--marker-top", `${top}px`);
    list.style.setProperty("--marker-height", `${activeLink.offsetHeight}px`);
    const view = pageToc.getBoundingClientRect();
    const link = activeLink.getBoundingClientRect();
    if (link.top < view.top || link.bottom > view.bottom) {
      pageToc.scrollTop += link.top - view.top - pageToc.clientHeight / 2;
    }
  }

  window.addEventListener("resize", moveMarker, { passive: true, signal });

  // Scroll event handler
  let frame = 0;
  function onScroll() {
    if (!frame) {
      frame = requestAnimationFrame(() => {
        updateActiveLink();
        frame = 0;
      });
    }
  }

  window.addEventListener("scroll", onScroll, { passive: true, signal });

  // Also update on hash change (direct link navigation)
  window.addEventListener(
    "hashchange",
    () => {
      requestAnimationFrame(updateActiveLink);
    },
    { signal },
  );

  // Set initial active state after a small delay to ensure
  // browser has completed any hash-based scrolling
  const timeout = setTimeout(updateActiveLink, 100);
  signal.addEventListener(
    "abort",
    () => {
      clearTimeout(timeout);
      cancelAnimationFrame(frame);
    },
    { once: true },
  );
}

function initMobileNavigation() {
  const mobileSidebarContainer = document.querySelector(
    ".mobile-sidebar-container",
  );
  const mobileSidebarToggle = document.querySelector(".mobile-sidebar-toggle");
  const mobileSidebarBackdrop = document.querySelector(
    ".mobile-sidebar-backdrop",
  );
  const mobileSidebarClose = document.querySelector(".mobile-sidebar-close");

  if (!mobileSidebarToggle || !mobileSidebarContainer || !mobileSidebarBackdrop)
    return;

  const openMobileSidebar = () => {
    refreshMobileNavigation();
    mobileSidebarContainer.inert = false;
    mobileSidebarContainer.classList.add("active");
    mobileSidebarBackdrop.hidden = false;
    mobileSidebarBackdrop.classList.add("active");
    mobileSidebarToggle.setAttribute("aria-expanded", "true");
    mobileSidebarContainer.setAttribute("aria-hidden", "false");
    document.body.classList.add("mobile-sidebar-open");
    mobileSidebarClose?.focus();
    revealActiveSidebarLink(
      mobileSidebarContainer.querySelector(".mobile-sidebar-content"),
    );
  };

  const closeMobileSidebar = (restoreFocus = true) => {
    mobileSidebarContainer.classList.remove("active");
    mobileSidebarBackdrop.classList.remove("active");
    mobileSidebarToggle.setAttribute("aria-expanded", "false");
    mobileSidebarContainer.setAttribute("aria-hidden", "true");
    mobileSidebarContainer.inert = true;
    document.body.classList.remove("mobile-sidebar-open");
    if (restoreFocus) {
      mobileSidebarToggle.focus();
    }
    setTimeout(() => {
      if (!mobileSidebarBackdrop.classList.contains("active")) {
        mobileSidebarBackdrop.hidden = true;
      }
    }, 200);
  };

  mobileSidebarToggle.addEventListener("click", (e) => {
    e.stopPropagation();
    if (mobileSidebarContainer.classList.contains("active")) {
      closeMobileSidebar();
    } else {
      openMobileSidebar();
    }
  });

  mobileSidebarBackdrop.addEventListener("click", () => closeMobileSidebar());
  mobileSidebarClose?.addEventListener("click", () => closeMobileSidebar());
  mobileSidebarContainer.addEventListener("click", (event) => {
    if (event.target instanceof Element && event.target.closest("a")) {
      closeMobileSidebar(false);
    }
  });
  window.addEventListener("resize", () => {
    if (window.innerWidth > 800) {
      closeMobileSidebar(false);
    }
  });

  document.addEventListener("keydown", (event) => {
    if (!mobileSidebarContainer.classList.contains("active")) return;

    if (event.key === "Escape") {
      event.preventDefault();
      closeMobileSidebar();
      return;
    }

    if (event.key !== "Tab") return;

    const focusable = Array.from(
      mobileSidebarContainer.querySelectorAll(
        'a[href], button:not([disabled]), summary, input:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.getClientRects().length > 0);
    if (focusable.length === 0) return;

    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  });
}

function isEditableTarget(target) {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))
  );
}

function setupGlobalShortcuts() {
  document.addEventListener("keydown", (event) => {
    if (
      event.key !== "/" ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      isEditableTarget(event.target)
    ) {
      return;
    }

    const input =
      document.getElementById("options-filter") ??
      document.getElementById("search-page-input") ??
      document.getElementById("search-input");
    if (!input) return;

    event.preventDefault();
    input.focus();
  });
}

function setupNavbarKeyboardNavigation() {
  document.querySelectorAll(".header-nav").forEach((nav) => {
    nav.addEventListener("keydown", (event) => {
      if (!(event.target instanceof HTMLAnchorElement)) return;
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) {
        return;
      }

      const links = Array.from(nav.querySelectorAll("a[href]"));
      const currentIndex = links.indexOf(event.target);
      if (currentIndex < 0 || links.length === 0) return;

      event.preventDefault();
      let nextIndex = currentIndex;
      if (event.key === "ArrowLeft") {
        nextIndex = (currentIndex - 1 + links.length) % links.length;
      } else if (event.key === "ArrowRight") {
        nextIndex = (currentIndex + 1) % links.length;
      } else if (event.key === "Home") {
        nextIndex = 0;
      } else if (event.key === "End") {
        nextIndex = links.length - 1;
      }
      links[nextIndex].focus();
    });
  });
}

function setupOptionKeyboardNavigation(signal) {
  const input = document.getElementById("options-filter");
  const container = document.querySelector(
    ".options-index-list, .options-container",
  );
  if (!input || !container) return;

  const optionLinks = () =>
    Array.from(
      container.querySelectorAll(".option .option-anchor, .option-page-row"),
    ).filter((link) => !link.closest("[hidden]"));
  const focusOption = (link) => {
    link.focus({ preventScroll: true });
    link
      .closest(".option, .option-page-row")
      ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  };

  input.addEventListener(
    "keydown",
    (event) => {
      if (event.key !== "ArrowDown") return;
      const first = optionLinks()[0];
      if (!first) return;
      event.preventDefault();
      focusOption(first);
    },
    { signal },
  );

  container.addEventListener(
    "keydown",
    (event) => {
      if (!(event.target instanceof HTMLAnchorElement)) return;
      if (
        !["ArrowUp", "ArrowDown", "Home", "End", "Escape"].includes(event.key)
      ) {
        return;
      }

      event.preventDefault();
      if (event.key === "Escape") {
        input.focus();
        return;
      }

      const links = optionLinks();
      const currentIndex = links.indexOf(event.target);
      if (currentIndex < 0 || links.length === 0) return;

      let nextIndex = currentIndex;
      if (event.key === "ArrowUp") {
        nextIndex = Math.max(0, currentIndex - 1);
      } else if (event.key === "ArrowDown") {
        nextIndex = Math.min(links.length - 1, currentIndex + 1);
      } else if (event.key === "Home") {
        nextIndex = 0;
      } else if (event.key === "End") {
        nextIndex = links.length - 1;
      }

      focusOption(links[nextIndex]);
    },
    { signal },
  );
}

function announce(message) {
  let region = document.getElementById("ndg-status");
  if (!region) {
    region = document.createElement("div");
    region.id = "ndg-status";
    region.className = "visually-hidden";
    region.setAttribute("role", "status");
    document.body.append(region);
  }
  // Screen readers ignore an update to the same text, so clear it first.
  region.textContent = "";
  setTimeout(() => {
    region.textContent = message;
  }, 50);
}

function showCopied(button, message) {
  button.classList.add("copied");
  announce(message);
  clearTimeout(button.copiedTimeout);
  button.copiedTimeout = setTimeout(
    () => button.classList.remove("copied"),
    1600,
  );
}

// Skip option values since they are short and numerous.
function setupCodeCopy(content) {
  if (!content || !navigator.clipboard) return;
  content.querySelectorAll("pre").forEach((pre) => {
    if (pre.closest(".option, .code-block, h1, h2, h3, h4, h5, h6")) return;
    const wrapper = document.createElement("div");
    wrapper.className = "code-block";
    const button = document.createElement("button");
    button.type = "button";
    button.className = "code-copy";
    button.setAttribute("aria-label", "Copy code");
    button.title = "Copy code";
    button.addEventListener("click", () => {
      navigator.clipboard
        .writeText(pre.textContent.trimEnd())
        .then(() => showCopied(button, "Code copied"))
        .catch((error) => {
          console.error("Could not copy code:", error);
          announce("Could not copy the code");
        });
    });
    pre.replaceWith(wrapper);
    wrapper.append(pre, button);
  });
}

// `:target` does not update on `history.pushState`.
function highlightOption(option) {
  // The filter can hide the option that a link selects.
  const filter = document.getElementById("options-filter");
  if (option.hidden && filter) {
    filter.value = "";
    filter.dispatchEvent(new Event("change"));
  }

  document
    .querySelectorAll(".option.highlight")
    .forEach((previous) => previous.classList.remove("highlight"));
  option.classList.add("highlight");
}

let optionScrollRequest = 0;

function scrollToOption(element) {
  const request = ++optionScrollRequest;
  const container = element?.closest(".options-container");
  container?.classList.add("options-revealed");

  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      if (request !== optionScrollRequest || !element?.isConnected) return;
      element.scrollIntoView({
        behavior: "instant",
        block: "start",
      });
      requestAnimationFrame(() => {
        if (request === optionScrollRequest) {
          container?.classList.remove("options-revealed");
        }
      });
    });
  });
}

function setupOptionNavigation() {
  document.addEventListener("click", (event) => {
    if (!isPlainNavigationClick(event)) return;
    const link = event.target.closest('.options-page a[href^="#option-"]');
    if (!link) return;

    const target = document.getElementById(
      decodeURIComponent(link.hash.slice(1)),
    );
    if (!target) return;

    event.preventDefault();
    history.pushState(null, "", link.hash);
    highlightOption(target);
    scrollToOption(target);
  });
}

function setupOptionChunkLoading(signal) {
  const manifestElement = document.getElementById("options-chunk-manifest");
  const loader = document.querySelector(".options-chunk-loader");
  if (!manifestElement || !loader) return null;

  const status = loader.querySelector(".options-chunk-status");
  const chunks = Array.from(loader.querySelectorAll("[data-options-chunk]"));
  let manifest;
  try {
    manifest = JSON.parse(manifestElement.textContent);
  } catch {
    if (status)
      status.textContent = "The remaining options could not be loaded. Reload the page to try again.";
    return null;
  }

  const requests = new Map();
  const loadedChunks = new Set();
  let nextChunk = 0;

  const updateStatus = () => {
    const loaded = loadedChunks.size;
    if (!status) return;
    if (loaded === chunks.length) {
      status.remove();
    } else {
      status.textContent = `Loaded ${loaded + 1} of ${chunks.length + 1} parts. More options load as you scroll.`;
    }
  };

  const loadChunk = (index) => {
    if (!Number.isInteger(index) || !chunks[index]) return Promise.resolve();
    if (requests.has(index)) return requests.get(index);

    const chunk = chunks[index];
    const request = fetch(chunk.dataset.src, { signal })
      .then((response) => {
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        return response.text();
      })
      .then((html) => {
        chunk.innerHTML = html;
        // Late chunks miss the page sync, so match their pictures to the theme.
        syncThemedImages(currentTheme(), chunk);
        chunk.removeAttribute("data-src");
        loadedChunks.add(index);
        updateStatus();
      })
      .catch((error) => {
        if (error.name === "AbortError") return;
        chunk.classList.add("options-chunk-error");
        chunk.textContent = "These options could not be loaded. Reload the page to try again.";
        if (status) status.textContent = "Some options could not be loaded. Reload the page to try again.";
        throw error;
      });
    requests.set(index, request);
    return request;
  };

  const loadAll = () => Promise.all(chunks.map((_, index) => loadChunk(index)));
  const loadThrough = (index) =>
    Promise.all(chunks.slice(0, index + 1).map((_, i) => loadChunk(i)));

  const revealHashTarget = async () => {
    const id = decodeURIComponent(window.location.hash.slice(1));
    const chunkIndex = manifest.option_chunks?.[id];
    try {
      if (Number.isInteger(chunkIndex)) await loadThrough(chunkIndex);
    } catch {
      return;
    }
    if (signal.aborted) return;
    const target = document.getElementById(id);
    if (!target?.classList.contains("option")) return;
    highlightOption(target);
    scrollToOption(target);
  };

  const loadNext = () => {
    while (requests.has(nextChunk)) nextChunk += 1;
    if (nextChunk >= chunks.length) return Promise.resolve();
    const index = nextChunk;
    nextChunk += 1;
    return loadChunk(index);
  };

  if ("IntersectionObserver" in window) {
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          void loadNext().catch(() => {});
        }
      },
      { rootMargin: "1000px" },
    );
    observer.observe(status ?? loader);
    signal.addEventListener("abort", () => observer.disconnect(), {
      once: true,
    });
  } else {
    window.requestIdleCallback(() => void loadAll().catch(() => {}));
  }

  window.addEventListener("hashchange", () => void revealHashTarget(), {
    signal,
  });
  const hashReady = window.location.hash
    ? revealHashTarget()
    : Promise.resolve();

  return { hashReady, loadAll };
}

function getFilterRank({ name, searchText }, term) {
  const position = name.indexOf(term);
  return {
    rank: position === -1 ? 1 : 0,
    position: position === -1 ? searchText.indexOf(term) : position,
  };
}

function getFilterMatches(
  searchTerm,
  originalOrder,
  data,
  preserveOrder = false,
) {
  if (searchTerm === "") {
    return originalOrder.map((element, index) => ({ element, index }));
  }

  const terms = searchTerm.split(/\s+/).filter(Boolean);
  const firstTerm = terms[0] || "";

  const matches = data.filter((item) =>
    terms.every((term) => item.searchText.includes(term)),
  );
  if (preserveOrder) return matches;

  return matches.sort((a, b) => {
    const aRank = getFilterRank(a, firstTerm);
    const bRank = getFilterRank(b, firstTerm);
    return (
      aRank.rank - bRank.rank ||
      aRank.position - bRank.position ||
      a.index - b.index
    );
  });
}

function setFilteredItemVisibility(data, matches) {
  const visibleElements = new Set(matches.map((item) => item.element));
  for (const { element } of data) {
    const hidden = !visibleElements.has(element);
    if (element.hidden !== hidden) element.hidden = hidden;
  }
}

function reconcileFilteredItems({
  container,
  hiddenContainer,
  matches,
  data,
  reduceMotion,
  animateChanges,
  isCurrentRun,
  preserveOrder = false,
}) {
  if (preserveOrder) {
    setFilteredItemVisibility(data, matches);
    return;
  }

  for (const { element } of data) {
    element.classList.remove("filter-entering", "filter-leaving");
  }
  const visibleElements = new Set(matches.map((item) => item.element));
  const leaving = [];

  for (const item of data) {
    if (visibleElements.has(item.element)) continue;
    if (
      !animateChanges ||
      reduceMotion.matches ||
      !container.contains(item.element)
    ) {
      hiddenContainer.content.appendChild(item.element);
    } else {
      item.element.classList.add("filter-leaving");
      leaving.push(item.element);
    }
  }

  const updateVisibleItems = () => {
    if (!isCurrentRun()) return;
    for (const element of leaving) {
      element.classList.remove("filter-leaving");
      if (!visibleElements.has(element)) {
        hiddenContainer.content.appendChild(element);
      }
    }

    const entering = [];
    let reference = container.firstChild;
    for (const item of matches) {
      const wasHidden = !container.contains(item.element);
      if (wasHidden && animateChanges && !reduceMotion.matches) {
        item.element.classList.add("filter-entering");
        entering.push(item.element);
      }

      if (item.element === reference) {
        reference = reference.nextSibling;
      } else {
        container.insertBefore(item.element, reference);
      }
    }

    if (entering.length > 0) {
      requestAnimationFrame(() => {
        for (const element of entering) {
          element.classList.remove("filter-entering");
        }
      });
    }
  };

  if (leaving.length > 0 && animateChanges) {
    setTimeout(updateVisibleItems, 160);
  } else {
    updateVisibleItems();
  }
}

function setupListFilter(
  {
    inputId,
    containerSelector,
    itemSelector,
    nameSelector,
    noun,
    prepare,
    preserveOrder = false,
  },
  signal,
) {
  const input = document.getElementById(inputId);
  const container = document.querySelector(containerSelector);
  if (!input || !container) return;

  const hiddenContainer = preserveOrder
    ? null
    : document.createElement("template");
  if (hiddenContainer) document.body.appendChild(hiddenContainer);

  const filterResults = document.createElement("div");
  filterResults.className = "filter-results";
  filterResults.setAttribute("role", "status");
  input.parentNode.insertBefore(filterResults, input.nextSibling);

  const isMobile =
    window.innerWidth < 768 || /Mobi|Android/i.test(navigator.userAgent);
  let filterData = prepare ? null : collectFilterData();

  let lastTerm = "";
  let timeout = null;
  let filterRun = 0;
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

  function collectFilterData() {
    const items = Array.from(container.querySelectorAll(itemSelector));
    return {
      totalCount: items.length,
      animateChanges: items.length <= 100,
      originalOrder: items,
      data: items.map((element, index) => {
        const name = element.querySelector(nameSelector)?.textContent ?? "";
        return {
          element,
          index,
          name: name.toLowerCase(),
          searchText:
            `${element.id || ""} ${element.textContent || ""}`.toLowerCase(),
        };
      }),
    };
  }

  const applyFilter = async () => {
    if (!filterData && prepare) {
      try {
        await prepare();
      } catch {
        return;
      }
      if (signal.aborted) return;
      filterData = collectFilterData();
    }
    if (!filterData) return;

    const { totalCount, animateChanges, originalOrder, data } = filterData;
    const searchTerm = input.value.toLowerCase().trim();
    if (lastTerm === searchTerm) return;
    lastTerm = searchTerm;
    filterRun += 1;
    const currentRun = filterRun;
    const matches = getFilterMatches(
      searchTerm,
      originalOrder,
      data,
      preserveOrder,
    );
    reconcileFilteredItems({
      container,
      hiddenContainer,
      matches,
      data,
      reduceMotion,
      animateChanges,
      isCurrentRun: () => currentRun === filterRun,
      preserveOrder,
    });

    if (searchTerm !== "" && matches.length < totalCount) {
      filterResults.textContent =
        matches.length === 0
          ? `No matching ${noun}`
          : `${matches.length} of ${totalCount} ${noun}`;
    } else {
      filterResults.textContent = "";
    }

    if (
      container.getBoundingClientRect().top <
      input.getBoundingClientRect().top
    ) {
      container.scrollIntoView({ behavior: "instant" });
    }
  };

  const debounce = () => {
    clearTimeout(timeout);
    timeout = setTimeout(() => void applyFilter(), isMobile ? 200 : 100);
  };

  input.addEventListener("input", debounce, { signal });
  input.addEventListener("change", () => void applyFilter(), { signal });
  input.addEventListener(
    "keydown",
    (e) => {
      if (e.key === "Escape") {
        input.value = "";
        void applyFilter();
      }
    },
    { signal },
  );
  document.addEventListener(
    "visibilitychange",
    () => {
      if (!document.hidden && input.value) void applyFilter();
    },
    { signal },
  );
  signal.addEventListener(
    "abort",
    () => {
      clearTimeout(timeout);
      hiddenContainer?.remove();
    },
    { once: true },
  );

  if (input.value) void applyFilter();
}

// Mark the current top-nav item active by matching the URL, so it works for
// every entry (Options, Search, ...) rather than relying on server-side flags.
function markActiveNav() {
  const normalize = (p) => p.replace(/index\.html$/, "").replace(/\/$/, "");
  const here = normalize(window.location.pathname);
  document
    .querySelectorAll(".header-nav li.active")
    .forEach((item) => item.classList.remove("active"));
  document.querySelectorAll(".header-nav a[href]").forEach((link) => {
    const linkPath = normalize(
      new URL(link.getAttribute("href"), window.location.href).pathname,
    );
    // Treat split option pages as active under the options nav link.
    const ownsPage =
      document.body.classList.contains("options-page") &&
      link.getAttribute("href") === document.documentElement.dataset.optionsPath;
    if (linkPath && (linkPath === here || ownsPage)) {
      link.closest("li")?.classList.add("active");
    }
  });
}

// Get a URL's directory depth.
function clientPageDepth(url) {
  return new URL(".", url).pathname.split("/").length;
}

function isPlainNavigationClick(event) {
  return (
    !event.defaultPrevented &&
    event.button === 0 &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.shiftKey &&
    !event.altKey &&
    event.target instanceof Element
  );
}

async function loadClientPage(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const markup = await response.text();
  return new DOMParser().parseFromString(markup, "text/html");
}

function replaceClientPage(next, url, push, scrollX, scrollY) {
  const currentSidebar = document.querySelector(".sidebar");
  const currentContent = document.querySelector(".content");
  const nextSidebar = next.querySelector(".sidebar");
  const nextContent = next.querySelector(".content");
  if (
    [currentSidebar, currentContent, nextSidebar, nextContent].some(
      (item) => !item,
    )
  ) {
    throw new Error("page is missing its sidebar or content");
  }

  if (push) {
    history.pushState({ ndgClientPage: true, scrollX: 0, scrollY: 0 }, "", url);
  }

  const collapsed =
    document.documentElement.classList.contains("sidebar-collapsed");
  document.title = next.title;
  document.body.className = next.body.className;
  if (collapsed) document.body.classList.add("sidebar-collapsed");

  const sidebarScroll = currentSidebar.scrollTop;
  currentSidebar.replaceWith(nextSidebar);
  currentContent.replaceWith(nextContent);
  document.querySelector(".page-toc")?.remove();
  const nextPageToc = next.querySelector(".page-toc");
  if (nextPageToc) {
    document.querySelector(".container > footer")?.before(nextPageToc);
  }

  initializePage();
  restoreSidebarScroll(sidebarScroll);
  refreshMobileNavigation();
  requestAnimationFrame(() => window.scrollTo(scrollX, scrollY));
}

function transitionClientPage(update) {
  if (!document.startViewTransition) {
    update();
    return Promise.resolve();
  }
  return document.startViewTransition(update).updateCallbackDone;
}

function setupClientNavigation() {
  const optionsPath = document.documentElement.dataset.optionsPath;
  if (!optionsPath) return;

  let renderedPage = new URL(window.location.href);
  const optionsUrl = new URL(optionsPath, document.baseURI);
  if (optionsUrl.origin !== renderedPage.origin) return;

  const optionsIndexPath = optionsUrl.pathname.endsWith("/")
    ? `${optionsUrl.pathname}index.html`
    : null;
  const isOptionsPage = (url) =>
    url.origin === optionsUrl.origin &&
    (url.pathname === optionsUrl.pathname || url.pathname === optionsIndexPath);

  let navigating = false;
  const navigate = async (url, push, scrollX, scrollY) => {
    if (navigating) return;
    navigating = true;
    try {
      const next = await loadClientPage(url.href);
      await transitionClientPage(() => {
        replaceClientPage(next, url.href, push, scrollX, scrollY);
        renderedPage = url;
      });
    } catch {
      window.location.assign(url.href);
    } finally {
      navigating = false;
    }
  };

  document.addEventListener("click", (event) => {
    if (!isPlainNavigationClick(event)) return;
    const link = event.target.closest("a[href]");
    if (!link || link.target || link.hasAttribute("download")) return;

    const url = new URL(link.href, window.location.href);
    if (
      url.href.includes("#") ||
      !isOptionsPage(url) ||
      isOptionsPage(renderedPage) ||
      clientPageDepth(url) !== clientPageDepth(renderedPage)
    ) {
      return;
    }

    event.preventDefault();
    navigate(url, true, 0, 0);
  });

  window.addEventListener("popstate", (event) => {
    const url = new URL(window.location.href);
    if (
      url.pathname === renderedPage.pathname &&
      url.search === renderedPage.search
    ) {
      return;
    }
    if (
      !event.state?.ndgClientPage || !isOptionsPage(url) || url.href.includes("#")
    ) {
      window.location.reload();
      return;
    }
    const scrollX = Number.isFinite(event.state.scrollX)
      ? event.state.scrollX
      : 0;
    const scrollY = Number.isFinite(event.state.scrollY)
      ? event.state.scrollY
      : 0;
    navigate(url, false, scrollX, scrollY);
  });
}

function refreshMobileNavigation() {
  const mobileContainer = document.querySelector(".mobile-sidebar-container");
  if (!mobileContainer) return;

  const sidebar = document.querySelector(".sidebar");
  const mobileContent = document.querySelector(".mobile-sidebar-content");
  if (sidebar && mobileContent) {
    mobileContent.innerHTML = sidebar.innerHTML;
  }

  const headerNav = document.querySelector(".header-nav ul");
  const mobileSiteNav = document.querySelector(".mobile-sidebar-site-nav");
  if (headerNav && mobileSiteNav) {
    mobileSiteNav.innerHTML = headerNav.outerHTML;
  }
}

function setupOptionsFilter(signal, optionChunks) {
  const optionsIndexList = document.querySelector(".options-index-list");
  let config = {
    inputId: "options-filter",
    containerSelector: ".options-container",
    itemSelector: ".option",
    nameSelector: ".option-name",
    noun: "options",
    prepare: optionChunks?.loadAll,
    preserveOrder: true,
  };
  if (optionsIndexList) {
    config = {
      inputId: "options-filter",
      containerSelector: ".options-index-list",
      itemSelector: ".option-page-row",
      nameSelector: ".option-page-title",
      noun: "option groups",
    };
  }
  setupListFilter(config, signal);
  setupOptionKeyboardNavigation(signal);
}

function setupOptionsPage(signal, content) {
  const optionChunks = setupOptionChunkLoading(signal);

  if (window.location.hash) {
    const targetElement = document.getElementById(
      decodeURIComponent(window.location.hash.slice(1)),
    );
    if (targetElement) {
      if (targetElement.classList.contains("option")) {
        schedulePageTask(signal, () => scrollToOption(targetElement), 100);
        highlightOption(targetElement);
      } else {
        schedulePageTask(signal, () => targetElement.scrollIntoView(), 0);
      }
    }
  }

  setupOptionsFilter(signal, optionChunks);

  const highlightQuery = new URLSearchParams(window.location.search).get(
    "highlight",
  );
  if (!highlightQuery || !content) return;

  const queryTerms = highlightQuery
    .toLowerCase()
    .trim()
    .split(/\s+/)
    .filter((term) => term.length >= 2);
  if (queryTerms.length === 0) return;

  const ready = optionChunks
    ? window.location.hash
      ? optionChunks.hashReady
      : optionChunks.loadAll()
    : Promise.resolve();
  void ready
    .then(() => {
      if (!signal.aborted) highlightTextInContent(content, queryTerms, signal);
    })
    .catch(() => {});
}

function initializePage() {
  const signal = beginPageLifecycle();

  // The images of a new page follow the selected theme too.
  syncThemedImages(currentTheme());

  // Highlight the active nav item before the mobile nav is cloned from it.
  markActiveNav();

  // Initialize scroll spy for page TOC
  initScrollSpy(signal);

  // Template container for collapsed sidebar content (prevents Ctrl+F from finding hidden content)
  const sidebarHiddenContainer = document.createElement("template");

  // Handle sidebar section toggles - move content to template when collapsed
  document
    .querySelectorAll(".sidebar-section > .sidebar-section-content")
    .forEach((content) => {
      const details = content.parentElement;
      const toggleContent = () => {
        if (details.hasAttribute("open")) {
          // Section opened - move content back to DOM
          if (sidebarHiddenContainer.content.contains(content)) {
            const summary = details.querySelector("summary");
            details.insertBefore(
              content,
              summary ? summary.nextSibling : details.firstChild,
            );
          }
        } else {
          // Section closed - move content to template (removes from DOM, Ctrl+F won't find it)
          if (content.parentElement === details) {
            sidebarHiddenContainer.content.appendChild(content);
          }
        }
      };

      // Use MutationObserver to detect open/close changes
      const observer = new MutationObserver((mutations) => {
        mutations.forEach((mutation) => {
          if (mutation.attributeName === "open") {
            toggleContent();
          }
        });
      });

      observer.observe(details, { attributes: true });
      signal.addEventListener("abort", () => observer.disconnect(), {
        once: true,
      });

      // Initial state check
      if (!details.hasAttribute("open")) {
        sidebarHiddenContainer.content.appendChild(content);
      }
    });

  // Desktop Sidebar Toggle
  const sidebarToggle = document.querySelector(".sidebar-toggle");

  // On page load, sync the state from `documentElement` to `body`
  if (document.documentElement.classList.contains("sidebar-collapsed")) {
    document.body.classList.add("sidebar-collapsed");
  }

  if (sidebarToggle) {
    sidebarToggle.addEventListener(
      "click",
      function () {
        const isCollapsed =
          !document.documentElement.classList.contains("sidebar-collapsed");
        setSidebarCollapsed(isCollapsed);

        // On a narrow window the sidebar hides automatically, so do not
        // save that state as the preference of the reader.
        if (window.matchMedia(NARROW_SIDEBAR_QUERY).matches) return;
        try {
          localStorage.setItem("sidebar-collapsed", isCollapsed);
        } catch {
          // localStorage unavailable
        }
      },
      { signal },
    );
  }

  // Make headings clickable for anchor links
  const content = document.querySelector(".content");
  if (content) {
    const headings = content.querySelectorAll(
      "h1:not(.option-name), h2:not(.option-name), h3:not(.option-name), h4:not(.option-name), h5:not(.option-name), h6:not(.option-name)",
    );

    headings.forEach(function (heading) {
      // Generate a valid, unique ID for each heading
      if (!heading.id) {
        let baseId = heading.textContent
          .toLowerCase()
          .replace(/[^a-z0-9\s-_]/g, "") // remove invalid chars
          .replace(/^[^a-z]+/, "") // remove leading non-letters
          .replace(/[\s-_]+/g, "-")
          .replace(/^-+|-+$/g, "") // trim leading/trailing dashes
          .trim();
        if (!baseId) {
          baseId = "section";
        }
        let id = baseId;
        let counter = 1;
        while (document.getElementById(id)) {
          id = `${baseId}-${counter++}`;
        }
        heading.id = id;
      }

      if (!heading.closest(".lib-entry") && !heading.querySelector("a")) {
        const anchor = document.createElement("a");
        anchor.className = "heading-anchor";
        anchor.href = `#${heading.id}`;
        anchor.setAttribute(
          "aria-label",
          `Link to section: ${heading.textContent.trim()}`,
        );
        (heading.querySelector("pre") ?? heading).append(anchor);
      }

      heading.addEventListener(
        "click",
        function (event) {
          const link =
            event.target instanceof Element && event.target.closest("a[href]");
          if (link && !link.classList.contains("heading-anchor")) return;
          // Ignore clicks that finish a text selection.
          if (!link && window.getSelection()?.toString()) return;
          if (!isPlainNavigationClick(event)) return;

          event.preventDefault();
          history.pushState(null, "", `#${this.id}`);
          this.scrollIntoView();
        },
        { signal },
      );
    });
  }

  // Process footnotes
  if (content) {
    const footnoteContainer = document.querySelector(".footnotes-container");

    // Find all footnote references and create a footnotes section
    const footnoteRefs = content.querySelectorAll('a[href^="#fn"]');
    if (footnoteRefs.length > 0 && footnoteContainer) {
      const footnotesDiv = document.createElement("div");
      footnotesDiv.className = "footnotes";

      const footnotesHeading = document.createElement("h2");
      footnotesHeading.textContent = "Footnotes";
      footnotesDiv.appendChild(footnotesHeading);

      const footnotesList = document.createElement("ol");
      footnoteContainer.appendChild(footnotesDiv);
      footnotesDiv.appendChild(footnotesList);

      // Add footnotes
      document.querySelectorAll(".footnote").forEach((footnote) => {
        const id = footnote.id;
        const content = footnote.innerHTML;

        const li = document.createElement("li");
        li.id = id;
        li.innerHTML = content;

        // Add backlink
        const backlink = document.createElement("a");
        backlink.href = "#fnref:" + id.replace("fn:", "");
        backlink.className = "footnote-backlink";
        backlink.textContent = "↩";
        li.appendChild(backlink);

        footnotesList.appendChild(li);
      });
    }
  }

  // One delegated handler avoids attaching a listener to every option card.
  content?.addEventListener(
    "click",
    function (event) {
      if (!(event.target instanceof Element)) return;
      const copyLink = event.target.closest(".copy-link");
      if (!copyLink) return;

      event.preventDefault();
      event.stopPropagation();

      const option = copyLink.closest(".option");
      if (!option) return;

      const url = new URL(window.location.href);
      url.hash = option.id;

      navigator.clipboard
        .writeText(url.toString())
        .then(() => showCopied(copyLink, "Link copied"))
        .catch((error) => {
          console.error("Could not copy link:", error);
          announce("Could not copy the link");
        });
    },
    { signal },
  );

  setupCodeCopy(content);

  setupOptionsPage(signal, content);

  setupListFilter(
    {
      inputId: "lib-filter",
      containerSelector: ".lib-container",
      itemSelector: ".lib-entry",
      nameSelector: ".lib-entry-name",
      noun: "functions",
    },
    signal,
  );
}

// Light and dark theme. The inline script of each page applies the stored
// theme to `<html data-theme>` before the first paint. Without `data-theme`,
// the theme is `auto`. In auto mode, `data-theme-resolved` holds the system
// scheme so CSS waits for applyTheme before starting color transitions.
// Changes also update images and labels and dispatch `ndg:themechange` on
// `document` with the `mode` and the `resolved` theme.
const THEME_STORAGE_KEY = "theme";
const DARK_SCHEME_QUERY = "(prefers-color-scheme: dark)";

function currentTheme() {
  const theme = document.documentElement.dataset.theme;
  return theme === "light" || theme === "dark" ? theme : "auto";
}

function systemTheme() {
  return window.matchMedia(DARK_SCHEME_QUERY).matches ? "dark" : "light";
}

function resolveTheme(mode) {
  return mode === "auto" ? systemTheme() : mode;
}

function syncThemeAttributes(mode, resolved) {
  const { dataset } = document.documentElement;
  if (mode === "auto") {
    dataset.themeResolved = resolved;
    delete dataset.theme;
  } else {
    dataset.theme = mode;
    delete dataset.themeResolved;
  }
}

function saveThemePreference(mode) {
  try {
    if (mode === "auto") {
      localStorage.removeItem(THEME_STORAGE_KEY);
    } else {
      localStorage.setItem(THEME_STORAGE_KEY, mode);
    }
  } catch {
    // localStorage unavailable: the theme applies to this page only
  }
}

// A `<source media="(prefers-color-scheme: dark)">` of a `<picture>` follows
// only the system. For a selected theme, replace each color scheme feature
// with a feature that always matches or never matches. A browser shows the
// page on a bitmap screen, thus `(grid: 0)` always matches and `(grid: 1)`
// never matches. The `data-scheme-media` attribute keeps the original query.
function syncThemedImages(mode, root = document) {
  root
    .querySelectorAll(
      "picture > source[media*='prefers-color-scheme'], picture > source[data-scheme-media]",
    )
    .forEach((source) => {
      source.dataset.schemeMedia ??= source.media;
      source.media =
        mode === "auto"
          ? source.dataset.schemeMedia
          : source.dataset.schemeMedia.replace(
              /\(\s*prefers-color-scheme\s*:\s*(light|dark)\s*\)/gi,
              (_, scheme) =>
                scheme.toLowerCase() === mode ? "(grid: 0)" : "(grid: 1)",
            );
    });
}

// The label tells what a click does, as the icon does.
function syncThemeToggles(resolved) {
  const label =
    resolved === "dark"
      ? "Switch to the light theme"
      : "Switch to the dark theme";
  document.querySelectorAll("[data-theme-toggle]").forEach((toggle) => {
    toggle.setAttribute("aria-label", label);
    toggle.setAttribute("title", label);
  });
}

let themeTransitionFrame;

function startThemeTransition() {
  // Use one color duration for the switch without changing normal hover timing.
  const root = document.documentElement;
  cancelAnimationFrame(themeTransitionFrame);
  root.classList.add("theme-changing");
  // Keep the class through a paint; running transitions retain their timing.
  themeTransitionFrame = requestAnimationFrame(() => {
    themeTransitionFrame = requestAnimationFrame(() => {
      root.classList.remove("theme-changing");
    });
  });
}

function applyTheme(mode) {
  startThemeTransition();
  const resolved = resolveTheme(mode);
  syncThemeAttributes(mode, resolved);
  syncThemeToggles(resolved);
  syncThemedImages(mode);
  document.dispatchEvent(
    new CustomEvent("ndg:themechange", {
      detail: { mode, resolved },
    }),
  );
}

// The toggle selects the other theme. When the other theme is the theme of
// the system, the toggle removes the selection and goes back to `auto`.
function nextTheme(mode, system) {
  const resolved = mode === "auto" ? system : mode;
  const other = resolved === "dark" ? "light" : "dark";
  return other === system ? "auto" : other;
}

function setupThemeToggle() {
  const mode = currentTheme();
  const resolved = resolveTheme(mode);
  syncThemeAttributes(mode, resolved);
  syncThemeToggles(resolved);

  document.addEventListener("click", (event) => {
    if (!event.target.closest?.("[data-theme-toggle]")) return;
    const mode = nextTheme(currentTheme(), systemTheme());
    saveThemePreference(mode);
    applyTheme(mode);
  });

  // Change the resolved scheme and transition timing together in auto mode.
  window.matchMedia(DARK_SCHEME_QUERY).addEventListener("change", () => {
    if (currentTheme() === "auto") applyTheme("auto");
  });
}

// Below this width, the open sidebar covers the centered content. Keep in
// sync with the `<head>` script of the templates and with `default.css`.
const NARROW_SIDEBAR_QUERY = "(max-width: 1099px)";

function setSidebarCollapsed(collapsed) {
  // A hidden sidebar cannot keep the focus, thus move it to the toggle.
  if (collapsed) {
    const sidebar = document.querySelector(".sidebar");
    if (sidebar?.contains(document.activeElement)) {
      document.querySelector(".sidebar-toggle")?.focus();
    }
  }
  document.documentElement.classList.toggle("sidebar-collapsed", collapsed);
  document.body.classList.toggle("sidebar-collapsed", collapsed);
}

function storedSidebarCollapsed() {
  try {
    return localStorage.getItem("sidebar-collapsed") === "true";
  } catch {
    return false;
  }
}

// Hide the sidebar on a narrow window, where it covers the content. The
// reader can open it, and it hides again after a click on a link or outside
// of it. On a wide window, the sidebar uses the state that the reader saved.
function setupSidebarAutoHide() {
  const narrow = window.matchMedia(NARROW_SIDEBAR_QUERY);
  if (narrow.matches) setSidebarCollapsed(true);

  narrow.addEventListener("change", () => {
    setSidebarCollapsed(narrow.matches || storedSidebarCollapsed());
  });

  document.addEventListener("click", (event) => {
    if (
      !narrow.matches ||
      document.documentElement.classList.contains("sidebar-collapsed") ||
      !(event.target instanceof Element)
    ) {
      return;
    }
    if (
      event.target.closest(".sidebar a") ||
      !event.target.closest(".sidebar, .sidebar-toggle")
    ) {
      setSidebarCollapsed(true);
    }
  });
}

const SIDEBAR_SCROLL_KEY = "sidebar-scroll";

// Scroll a sidebar to put the link of the current page in the center, unless
// the full link is in view.
function revealActiveSidebarLink(sidebar) {
  const link = sidebar?.querySelector("a.active");
  if (!link) return;
  const view = sidebar.getBoundingClientRect();
  const rect = link.getBoundingClientRect();
  if (rect.top >= view.top && rect.bottom <= view.bottom) return;
  sidebar.scrollTop += rect.top - view.top -
    (sidebar.clientHeight - rect.height) / 2;
}

// Keep the sidebar links in the same position after a page load. If the
// link of the current page is then out of view, put it in the center.
function restoreSidebarScroll(scrollTop) {
  const sidebar = document.querySelector(".sidebar");
  if (!sidebar) return;
  if (Number.isFinite(scrollTop)) sidebar.scrollTop = scrollTop;
  revealActiveSidebarLink(sidebar);
}

function storedSidebarScroll() {
  try {
    const value = sessionStorage.getItem(SIDEBAR_SCROLL_KEY);
    return value === null ? NaN : Number(value);
  } catch {
    return NaN;
  }
}

function setupSidebarScrollMemory() {
  window.addEventListener("pagehide", () => {
    const sidebar = document.querySelector(".sidebar");
    if (!sidebar) return;
    try {
      sessionStorage.setItem(SIDEBAR_SCROLL_KEY, String(sidebar.scrollTop));
    } catch {
      // sessionStorage unavailable
    }
  });
}

function initializeGlobalBehavior() {
  if (!document.querySelector(".mobile-sidebar-toggle")) createMobileElements();
  initMobileNavigation();
  setupSidebarAutoHide();
  setupSidebarScrollMemory();
  setupGlobalShortcuts();
  setupNavbarKeyboardNavigation();
  setupOptionNavigation();
  setupClientNavigation();
  setupThemeToggle();
}

document.addEventListener("DOMContentLoaded", () => {
  initializeGlobalBehavior();
  initializePage();
  restoreSidebarScroll(storedSidebarScroll());
});
