import source from "./main.js" with { type: "text" };

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function loadMain(requestAnimationFrame, browser = {}) {
  const window = browser.window ?? {
    requestIdleCallback() {},
    cancelIdleCallback() {},
  };
  const document = browser.document ?? { addEventListener() {} };
  return new Function(
    "window",
    "document",
    "requestAnimationFrame",
    "cancelAnimationFrame",
    "fetch",
    "DOMParser",
    "IntersectionObserver",
    "localStorage",
    "Element",
    `${source};
    return {
      loadClientPage,
      scrollToOption,
      transitionClientPage,
      setupOptionChunkLoading,
      syncThemedImages,
      nextTheme,
      applyTheme,
      setupThemeToggle,
      currentTheme,
      getFilterMatches,
      setFilteredItemVisibility,
      setupSidebarAutoHide,
      setSidebarCollapsed,
      restoreSidebarScroll,
      setupClientNavigation,
      highlightOption,
    };`,
  )(
    window,
    document,
    requestAnimationFrame,
    browser.cancelAnimationFrame,
    browser.fetch,
    browser.DOMParser,
    browser.IntersectionObserver,
    browser.localStorage,
    browser.Element,
  );
}

Deno.test(
  "option filtering preserves order and restores cards when cleared",
  () => {
    const { getFilterMatches, setFilteredItemVisibility } = loadMain(() => {});
    const original = [{ hidden: false }, { hidden: false }, { hidden: false }];
    const data = [
      {
        element: original[0],
        index: 0,
        name: "alpha",
        searchText: "alpha files source",
      },
      {
        element: original[1],
        index: 1,
        name: "files",
        searchText: "files source",
      },
      {
        element: original[2],
        index: 2,
        name: "other",
        searchText: "other enable",
      },
    ];

    const matches = getFilterMatches("files source", original, data, true);
    assert(matches.length === 2, "every query term must match");
    assert(matches[0].element === original[0], "option order stays stable");
    setFilteredItemVisibility(data, matches);
    assert(
      !original[0].hidden && !original[1].hidden,
      "matches remain visible",
    );
    assert(original[2].hidden, "nonmatches are hidden");

    setFilteredItemVisibility(
      data,
      getFilterMatches("missing", original, data, true),
    );
    assert(
      original.every((element) => element.hidden),
      "no matches hides all cards",
    );
    setFilteredItemVisibility(data, getFilterMatches("", original, data, true));
    assert(
      original.every((element) => !element.hidden),
      "clearing restores all cards",
    );
    assert(
      getFilterMatches("files", original, data)[0].element === original[1],
      "other list filters retain relevance sorting",
    );
  },
);

Deno.test(
  "unchanged option visibility does not trigger attribute mutations",
  () => {
    const { setFilteredItemVisibility } = loadMain(() => {});
    let hidden = false;
    let writes = 0;
    const element = {
      get hidden() {
        return hidden;
      },
      set hidden(value) {
        hidden = value;
        writes += 1;
      },
    };
    const data = [{ element }];

    setFilteredItemVisibility(data, data);
    assert(writes === 0, "visible matches need no attribute write");
    setFilteredItemVisibility(data, []);
    assert(writes === 1 && hidden, "a newly hidden card changes once");
    setFilteredItemVisibility(data, []);
    assert(writes === 1, "already hidden cards need no attribute write");
    setFilteredItemVisibility(data, data);
    assert(writes === 2 && !hidden, "a restored card changes once");
  },
);

Deno.test("scrolling loads one option chunk at a time", async () => {
  const requested = [];
  let observe;
  class IntersectionObserver {
    constructor(callback) {
      observe = callback;
    }
    observe() {}
    disconnect() {}
  }
  const chunks = [0, 1].map((index) => ({
    dataset: { src: `chunk-${index}.html` },
    removeAttribute() {},
    querySelectorAll: () => [],
    set innerHTML(_html) {},
  }));
  const status = { textContent: "", remove() {} };
  const loader = {
    querySelector: () => status,
    querySelectorAll: () => chunks,
  };
  const document = {
    addEventListener() {},
    documentElement: { dataset: {} },
    getElementById: () => ({
      textContent: JSON.stringify({ option_chunks: {} }),
    }),
    querySelector: () => loader,
  };
  const window = {
    IntersectionObserver,
    location: { hash: "" },
    addEventListener() {},
    requestIdleCallback() {},
    cancelIdleCallback() {},
  };
  const fetch = (url) => {
    requested.push(url);
    return Promise.resolve({ ok: true, text: () => Promise.resolve(url) });
  };
  const { setupOptionChunkLoading } = loadMain(() => {}, {
    document,
    fetch,
    IntersectionObserver,
    window,
  });

  setupOptionChunkLoading(new AbortController().signal);
  observe([{ isIntersecting: true }]);
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert(requested.join(",") === "chunk-0.html", "only the next chunk loads");

  observe([{ isIntersecting: true }]);
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert(
    requested.join(",") === "chunk-0.html,chunk-1.html",
    "the following intersection loads the following chunk",
  );
});

Deno.test("deep option anchors load every preceding chunk", async () => {
  const requested = [];
  let targetAvailable = false;
  const targetClasses = new Set();
  const target = {
    isConnected: true,
    classList: {
      add: (name) => targetClasses.add(name),
      contains: (name) => name === "option",
    },
    closest: () => ({ classList: { add() {}, remove() {} } }),
    scrollIntoView() {},
  };
  const chunks = [0, 1].map((index) => ({
    dataset: { src: `chunk-${index}.html` },
    classList: { add() {} },
    removeAttribute() {},
    querySelectorAll: () => [],
    set innerHTML(_html) {
      if (index === 1) targetAvailable = true;
    },
  }));
  const status = { textContent: "", remove() {} };
  const loader = {
    querySelector: () => status,
    querySelectorAll: () => chunks,
  };
  const manifest = {
    textContent: JSON.stringify({ option_chunks: { "option-deep": 1 } }),
  };
  const document = {
    addEventListener() {},
    documentElement: { dataset: {} },
    getElementById(id) {
      if (id === "options-chunk-manifest") return manifest;
      return id === "option-deep" && targetAvailable ? target : null;
    },
    querySelector: () => loader,
    querySelectorAll: () => [],
  };
  const window = {
    location: { hash: "#option-deep" },
    addEventListener() {},
    requestIdleCallback() {},
    cancelIdleCallback() {},
  };
  const fetch = (url) => {
    requested.push(url);
    return Promise.resolve({ ok: true, text: () => Promise.resolve(url) });
  };
  const { setupOptionChunkLoading } = loadMain(() => {}, {
    document,
    fetch,
    window,
  });

  const loading = setupOptionChunkLoading(new AbortController().signal);
  await loading.hashReady;

  assert(
    requested.join(",") === "chunk-0.html,chunk-1.html",
    "a deep anchor must load every preceding chunk to keep its position stable",
  );
  assert(targetClasses.has("highlight"), "the deep option must be highlighted");
});

Deno.test("a loaded option chunk follows the selected theme", async () => {
  const source = { dataset: {}, media: "(prefers-color-scheme: dark)" };
  let loaded = false;
  const chunk = {
    dataset: { src: "chunk-0.html" },
    removeAttribute() {},
    querySelectorAll: () => (loaded ? [source] : []),
    set innerHTML(_html) {
      loaded = true;
    },
  };
  const loader = {
    querySelector: () => ({ textContent: "", remove() {} }),
    querySelectorAll: () => [chunk],
  };
  // The page has no pictures of its own, so only a sync of the chunk finds one.
  const document = {
    addEventListener() {},
    documentElement: { dataset: { theme: "dark" } },
    getElementById: () => ({ textContent: "{}" }),
    querySelector: () => loader,
    querySelectorAll: () => [],
  };
  const window = {
    location: { hash: "" },
    addEventListener() {},
    requestIdleCallback() {},
  };
  const fetch = () =>
    Promise.resolve({ ok: true, text: () => Promise.resolve("<picture>") });
  const { setupOptionChunkLoading } = loadMain(() => {}, {
    document,
    fetch,
    window,
  });

  await setupOptionChunkLoading(new AbortController().signal).loadAll();

  assert(
    source.media === "(grid: 0)",
    "a picture in a loaded chunk must follow the selected dark theme",
  );
});

Deno.test("client navigation parses only a complete response", async () => {
  let finishResponse;
  let parsedMarkup;
  const fetch = () =>
    Promise.resolve({
      ok: true,
      text: () =>
        new Promise((resolve) => {
          finishResponse = resolve;
        }),
    });
  class DOMParser {
    parseFromString(markup) {
      parsedMarkup = markup;
      return { markup };
    }
  }
  const { loadClientPage } = loadMain(() => {}, { fetch, DOMParser });

  const loading = loadClientPage("options.html");
  await Promise.resolve();
  await Promise.resolve();
  assert(parsedMarkup === undefined, "partial markup must not be parsed");

  finishResponse("<html>complete</html>");
  const page = await loading;
  assert(
    parsedMarkup === "<html>complete</html>",
    "complete markup must be parsed",
  );
  assert(page.markup === parsedMarkup, "the parsed page must be returned");
});

Deno.test(
  "client navigation keeps the old view until replacement",
  async () => {
    let finishTransition;
    let replaced = false;
    const document = {
      addEventListener() {},
      startViewTransition(callback) {
        return {
          updateCallbackDone: new Promise((resolve) => {
            finishTransition = () => {
              callback();
              resolve();
            };
          }),
        };
      },
    };
    const { transitionClientPage } = loadMain(() => {}, { document });

    const transitioned = transitionClientPage(() => {
      replaced = true;
    });
    assert(!replaced, "replacement must wait for the captured old view");
    finishTransition();
    await transitioned;
    assert(replaced, "replacement must run inside the transition callback");
  },
);

Deno.test("a selected option clears the filter that hides it", () => {
  const events = [];
  const filter = {
    value: "clobber",
    dispatchEvent: (event) => events.push(event.type),
  };
  const document = {
    addEventListener() {},
    getElementById: (id) => (id === "options-filter" ? filter : null),
    querySelectorAll: () => [],
  };
  const { highlightOption } = loadMain(() => {}, { document });
  const classes = [];
  const option = (hidden) => ({
    hidden,
    classList: { add: (name) => classes.push(name) },
  });

  highlightOption(option(false));
  assert(filter.value === "clobber", "a visible option keeps the filter");
  highlightOption(option(true));
  assert(filter.value === "", "a hidden option clears the filter");
  assert(events.join() === "change", "the list updates once");
  assert(classes.length === 2, "both options are highlighted");
});

Deno.test("option scrolling reveals contained cards before aligning", () => {
  const frames = [];
  const { scrollToOption } = loadMain((callback) => frames.push(callback));
  const classes = new Set();
  const calls = [];
  const container = {
    classList: {
      add: (name) => classes.add(name),
      remove: (name) => classes.delete(name),
    },
  };
  const option = {
    isConnected: true,
    closest: () => container,
    scrollIntoView: (settings) => calls.push(settings),
  };

  scrollToOption(option);
  assert(classes.has("options-revealed"), "options must be revealed first");
  assert(calls.length === 0, "scrolling must wait for layout");

  frames.shift()();
  assert(calls.length === 0, "scrolling must wait for a second layout frame");
  frames.shift()();
  assert(calls.length === 1, "the option must be aligned once");
  assert(calls[0].behavior === "instant", "deep jumps must not animate");
  assert(calls[0].block === "start", "the option must align to the top");
  assert(
    classes.has("options-revealed"),
    "options must stay visible while aligning",
  );

  frames.shift()();
  assert(!classes.has("options-revealed"), "containment must resume afterward");
});

function themeBrowser(dark) {
  return {
    window: {
      requestIdleCallback() {},
      cancelIdleCallback() {},
      matchMedia: () => ({ matches: dark }),
    },
    document: { addEventListener() {} },
  };
}

Deno.test("a selected theme selects the matching picture source", () => {
  const { syncThemedImages } = loadMain(() => {}, themeBrowser(false));
  const dark = { dataset: {}, media: "(prefers-color-scheme: dark)" };
  const wide = {
    dataset: {},
    media: "(min-width: 800px) and (prefers-color-scheme: light)",
  };
  const root = { querySelectorAll: () => [dark, wide] };

  syncThemedImages("dark", root);
  assert(dark.media === "(grid: 0)", "the dark source always matches");
  assert(
    wide.media === "(min-width: 800px) and (grid: 1)",
    "the light source never matches, and keeps its other conditions",
  );

  syncThemedImages("light", root);
  assert(dark.media === "(grid: 1)", "the dark source never matches");
  assert(
    wide.media === "(min-width: 800px) and (grid: 0)",
    "the light source matches on a wide screen",
  );

  syncThemedImages("auto", root);
  assert(
    dark.media === "(prefers-color-scheme: dark)",
    "the original query is restored",
  );
  assert(
    wide.media === "(min-width: 800px) and (prefers-color-scheme: light)",
    "the original query is restored",
  );
});

Deno.test("the theme toggle goes back to the system theme", () => {
  const { nextTheme } = loadMain(() => {}, themeBrowser(false));
  assert(nextTheme("auto", "light") === "dark", "auto in light selects dark");
  assert(nextTheme("dark", "light") === "auto", "dark goes back to auto");
  assert(nextTheme("auto", "dark") === "light", "auto in dark selects light");
  assert(nextTheme("light", "light") === "dark", "a pinned light selects dark");
  assert(nextTheme("light", "dark") === "auto", "light goes back to auto");
});

function themeToggleFixture(dark, mode = "auto") {
  const classes = new Set();
  const schemeChanges = [];
  const dataset = new Proxy(mode === "auto" ? {} : { theme: mode }, {
    set(target, key, value) {
      if (key === "themeResolved") {
        schemeChanges.push({
          value,
          transitioning: classes.has("theme-changing"),
        });
      }
      target[key] = value;
      return true;
    },
  });
  const root = {
    dataset,
    classList: {
      add: (name) => classes.add(name),
      remove: (name) => classes.delete(name),
    },
  };
  const events = [];
  const labels = {};
  const listeners = {};
  const mediaListeners = {};
  const media = {
    matches: dark,
    addEventListener: (type, listener) => (mediaListeners[type] = listener),
  };
  const stored = new Map(mode === "auto" ? [] : [["theme", mode]]);
  const browser = themeBrowser(dark);
  browser.window.matchMedia = () => media;
  browser.cancelAnimationFrame = () => {};
  browser.localStorage = {
    setItem: (key, value) => stored.set(key, value),
    removeItem: (key) => stored.delete(key),
  };
  browser.document = {
    documentElement: root,
    addEventListener: (type, listener) => (listeners[type] = listener),
    querySelectorAll: (selector) =>
      selector === "[data-theme-toggle]"
        ? [{ setAttribute: (key, value) => (labels[key] = value) }]
        : [],
    dispatchEvent: (event) => events.push(event.detail),
  };
  const theme = loadMain(() => {}, browser);
  theme.setupThemeToggle();
  return {
    ...theme,
    root,
    classes,
    events,
    labels,
    schemeChanges,
    stored,
    media,
    reportSystemChange: () => mediaListeners.change(),
    click: () => listeners.click({ target: { closest: () => true } }),
  };
}

Deno.test("auto mode waits for the OS listener to change the palette", () => {
  for (const dark of [false, true]) {
    const fixture = themeToggleFixture(dark);
    assert(
      fixture.root.dataset.themeResolved === (dark ? "dark" : "light"),
      "initialization pins the current system scheme",
    );
    assert(fixture.events.length === 0, "initialization sends no theme event");
    assert(fixture.classes.size === 0, "initialization starts no transition");

    for (const nextDark of [!dark, dark]) {
      const previous = fixture.root.dataset.themeResolved;
      fixture.media.matches = nextDark;
      assert(
        fixture.root.dataset.themeResolved === previous,
        "the palette stays on the old scheme before event delivery",
      );
      fixture.reportSystemChange();
      const resolved = nextDark ? "dark" : "light";
      assert(fixture.currentTheme() === "auto", "OS changes keep auto mode");
      assert(
        fixture.root.dataset.themeResolved === resolved &&
          fixture.schemeChanges.at(-1).transitioning,
        "the new palette is applied with shared transition timing",
      );
      const event = fixture.events.at(-1);
      assert(
        event.mode === "auto" && event.resolved === resolved,
        "events report auto mode and the new system scheme",
      );
      assert(
        fixture.labels["aria-label"] ===
          `Switch to the ${nextDark ? "light" : "dark"} theme`,
        "the toggle label follows the resolved scheme",
      );
      assert(
        !fixture.stored.has("theme"),
        "OS changes save no explicit choice",
      );
    }
  }
});

Deno.test("explicit choices ignore OS changes and can return to auto", () => {
  for (const mode of ["light", "dark"]) {
    const fixture = themeToggleFixture(mode !== "dark", mode);
    fixture.media.matches = mode === "dark";
    fixture.reportSystemChange();
    assert(
      fixture.currentTheme() === mode,
      "the explicit choice remains active",
    );
    assert(fixture.events.length === 0, "OS changes send no override event");
    assert(
      fixture.classes.size === 0,
      "OS changes start no override transition",
    );

    fixture.click();
    const other = mode === "dark" ? "light" : "dark";
    assert(
      fixture.stored.get("theme") === other,
      "a click saves the other theme",
    );
    assert(
      !fixture.root.dataset.themeResolved,
      "explicit choices use data-theme without an auto scheme",
    );
    fixture.click();
    assert(
      fixture.currentTheme() === "auto",
      "the second click returns to auto",
    );
    assert(
      !fixture.stored.has("theme"),
      "returning to auto clears the saved choice",
    );
    assert(
      fixture.root.dataset.themeResolved === mode,
      "auto uses the system scheme",
    );

    fixture.media.matches = mode !== "dark";
    fixture.reportSystemChange();
    assert(
      fixture.root.dataset.themeResolved === other,
      "auto follows later OS changes",
    );
    assert(
      fixture.currentTheme() === "auto",
      "the resolved scheme is not a choice",
    );
  }
});

Deno.test(
  "rapid theme changes keep transition timing until the next paint",
  () => {
    const frames = new Map();
    let nextFrame = 0;
    const classes = new Set();
    const root = {
      dataset: {},
      classList: {
        add: (name) => classes.add(name),
        remove: (name) => classes.delete(name),
      },
    };
    const events = [];
    const browser = themeBrowser(false);
    browser.cancelAnimationFrame = (id) => frames.delete(id);
    browser.document = {
      addEventListener() {},
      documentElement: root,
      querySelectorAll: () => [],
      dispatchEvent: (event) => events.push(event.detail),
    };
    const { applyTheme } = loadMain((callback) => {
      frames.set(++nextFrame, callback);
      return nextFrame;
    }, browser);
    const paint = () => {
      const pending = [...frames.values()];
      frames.clear();
      pending.forEach((callback) => callback());
    };

    applyTheme("dark");
    paint();
    applyTheme("light");
    paint();
    assert(
      classes.has("theme-changing"),
      "an older cleanup must not end the new switch",
    );
    assert(root.dataset.theme === "light", "the latest selection wins");
    paint();
    assert(
      !classes.has("theme-changing"),
      "normal hover timing resumes after paint",
    );
    assert(frames.size === 0, "no animation frames remain pending");
    assert(
      events.length === 2 && events[1].resolved === "light",
      "theme events follow each selection",
    );
  },
);

function sidebarBrowser(matches) {
  const classList = () => {
    const names = new Set();
    return {
      contains: (name) => names.has(name),
      toggle: (name, force) => (force ? names.add(name) : names.delete(name)),
    };
  };
  const query = { matches, listener: null };
  query.addEventListener = (_type, listener) => {
    query.listener = listener;
  };
  class Element {}
  const sidebarLink = new Element();
  const toggle = new Element();
  toggle.focus = () => {
    browser.document.activeElement = toggle;
  };
  const elements = {
    ".sidebar": { contains: (element) => element === sidebarLink },
    ".sidebar-toggle": toggle,
  };
  const browser = {
    Element,
    query,
    sidebarLink,
    toggle,
    clicks: [],
    window: { matchMedia: () => query },
    document: {
      activeElement: null,
      documentElement: { classList: classList() },
      body: { classList: classList() },
      querySelector: (selector) => elements[selector] ?? null,
      addEventListener(type, listener) {
        if (type === "click") browser.clicks.push(listener);
      },
    },
  };
  browser.click = (selectors) => {
    const target = new Element();
    target.closest = (selector) =>
      selectors.includes(selector) ? target : null;
    for (const listener of browser.clicks) listener({ target });
  };
  browser.collapsed = () =>
    browser.document.documentElement.classList.contains("sidebar-collapsed");
  return browser;
}

Deno.test("a narrow window hides the sidebar until the reader opens it", () => {
  const browser = sidebarBrowser(true);
  const { setupSidebarAutoHide, setSidebarCollapsed } = loadMain(
    () => {},
    browser,
  );
  setupSidebarAutoHide();
  assert(browser.collapsed(), "a narrow window starts with a hidden sidebar");

  setSidebarCollapsed(false);
  browser.click([".sidebar, .sidebar-toggle"]);
  assert(!browser.collapsed(), "a click in the sidebar keeps it open");

  browser.click([".sidebar a", ".sidebar, .sidebar-toggle"]);
  assert(browser.collapsed(), "a click on a sidebar link hides it");

  setSidebarCollapsed(false);
  browser.click([]);
  assert(browser.collapsed(), "a click outside of the sidebar hides it");

  browser.query.matches = false;
  browser.query.listener();
  assert(!browser.collapsed(), "a wide window shows the sidebar again");

  browser.click([]);
  assert(!browser.collapsed(), "on a wide window, a click does not hide it");
});

Deno.test("a hidden sidebar gives the focus to the toggle", () => {
  const browser = sidebarBrowser(true);
  const { setupSidebarAutoHide, setSidebarCollapsed } = loadMain(
    () => {},
    browser,
  );
  setupSidebarAutoHide();
  assert(
    browser.document.activeElement === null,
    "the first hide does not move the focus",
  );

  setSidebarCollapsed(false);
  browser.document.activeElement = browser.sidebarLink;
  browser.click([".sidebar a", ".sidebar, .sidebar-toggle"]);
  assert(
    browser.document.activeElement === browser.toggle,
    "the focus moves from a sidebar link to the toggle",
  );
});

function scrollBrowser(linkTop, linkHeight = 30) {
  // A sidebar 400px high at the top of the window. `linkTop` is the offset
  // of the active link in the sidebar content.
  const sidebar = {
    scrollTop: 0,
    clientHeight: 400,
    getBoundingClientRect: () => ({ top: 0, bottom: 400 }),
    querySelector: () => link,
  };
  const link = {
    getBoundingClientRect: () => ({
      top: linkTop - sidebar.scrollTop,
      bottom: linkTop - sidebar.scrollTop + linkHeight,
      height: linkHeight,
    }),
  };
  return {
    sidebar,
    document: { addEventListener() {}, querySelector: () => sidebar },
  };
}

Deno.test("the sidebar keeps its scroll position when the active link is in view", () => {
  const browser = scrollBrowser(700);
  const { restoreSidebarScroll } = loadMain(() => {}, browser);
  restoreSidebarScroll(500);
  assert(browser.sidebar.scrollTop === 500, "the links stay in position");

  const top = scrollBrowser(0);
  loadMain(() => {}, top).restoreSidebarScroll(NaN);
  assert(top.sidebar.scrollTop === 0, "the first link stays at the top");
});

Deno.test("the sidebar centers an active link that is out of view", () => {
  const browser = scrollBrowser(1000);
  const { restoreSidebarScroll } = loadMain(() => {}, browser);
  restoreSidebarScroll(NaN);
  assert(
    browser.sidebar.scrollTop === 815,
    "the link moves to the center of the sidebar",
  );

  browser.sidebar.scrollTop = 0;
  restoreSidebarScroll(2000);
  assert(
    browser.sidebar.scrollTop === 815,
    "a stored position that hides the link is not kept",
  );
});

function clientNavigationBrowser(pathname, optionsPath) {
  const listeners = new Map();
  const requests = [];
  const navigations = [];
  const location = new URL(pathname, "https://example.org");
  location.assign = (url) => navigations.push(url);
  location.reload = () => navigations.push(location.href);

  class Link {
    constructor(href) {
      this.href = new URL(href, location.href).href;
    }
    closest() {
      return this;
    }
    hasAttribute() {
      return false;
    }
  }

  const addEventListener = (name, listener) => listeners.set(name, listener);
  const { setupClientNavigation } = loadMain(() => {}, {
    window: {
      requestIdleCallback() {},
      cancelIdleCallback() {},
      location,
      addEventListener,
    },
    document: {
      baseURI: location.href,
      documentElement: { dataset: { optionsPath } },
      addEventListener,
    },
    Element: Link,
    fetch(url) {
      requests.push(url);
      return new Promise(() => {});
    },
  });
  setupClientNavigation();

  return {
    click(href) {
      const event = {
        button: 0,
        target: new Link(href),
        defaultPrevented: false,
        preventDefault() {
          this.defaultPrevented = true;
        },
      };
      listeners.get("click")?.(event);
      return event.defaultPrevented;
    },
    pop(href) {
      location.href = new URL(href, location.href).href;
      listeners.get("popstate")?.({ state: null });
    },
    requests,
    navigations,
  };
}

Deno.test("flat sites leave an ordinary options/index.html link to the browser", () => {
  const browser = clientNavigationBrowser(
    "/docs/reference/intro.html",
    "../options.html",
  );

  assert(!browser.click("../options/index.html#setup"), "preserve #setup");
  assert(!browser.click("../options/index.html"), "not the generated page");
});

Deno.test("client navigation intercepts only fragment-free links to generated options", () => {
  const flat = clientNavigationBrowser("/docs/intro.html", "options.html");
  assert(!flat.click("options.html#option-example"), "preserve option anchor");
  assert(flat.click("options.html"), "swap the generated flat options page");

  const pretty = clientNavigationBrowser("/docs/intro/", "../options/");
  assert(!pretty.click("/elsewhere/options/"), "outside this site");
  assert(!pretty.click("https://other.example/docs/options/"), "other origin");
  assert(pretty.click("../options/"), "swap the generated pretty options page");

  const prettyIndex = clientNavigationBrowser("/docs/intro/", "../options/");
  assert(prettyIndex.click("../options/index.html"), "swap the pretty index alias");

  const deeper = clientNavigationBrowser("/docs/ref/intro/", "../../options/");
  assert(!deeper.click("../../options/"), "leave paths at another depth native");

  const withoutOptions = clientNavigationBrowser("/docs/intro.html");
  assert(!withoutOptions.click("options.html"), "no generated options page");
});

Deno.test("same-document history does not reload or fetch the current page", () => {
  const browser = clientNavigationBrowser("/docs/options/", "../options/");

  browser.pop("#option-example");
  assert(browser.navigations.length === 0, "let the browser handle the anchor");
  assert(browser.requests.length === 0, "options are already loaded");
});
