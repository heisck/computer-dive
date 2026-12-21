# Real-Time Voice-Driven Cross-Platform Computer-Use Agent: Technical Research Report

*Research compiled December 2026 for the open-source voice-driven desktop computer-use agent project (floating Sky/Skydive-style overlay, continuous voice control acting mid-utterance, local AI CLI subprocess brain, Windows/macOS/Linux GNOME Wayland).*

---

## 1. Sky (Software Applications Inc.), OpenAI Skydive (2025–2026), and Peer Systems

### 1.1 Sky (Software Applications Inc., May 2025 Preview) & OpenAI Acquisition (Oct 2025)

* **Origin & Acquisition:** Software Applications Incorporated was founded by former Apple automation leads Ari Weinstein and Conrad Kramer (creators of Workflow / Apple Shortcuts) with Kim Beverett ([MacStories](https://www.macstories.net/stories/sky-for-mac-preview/)). OpenAI officially acquired Software Applications Incorporated in October 2025 to bring Sky's macOS interface engineering into ChatGPT ([OpenAI](https://openai.com/index/openai-acquires-software-applications-incorporated/)).
* **Sky UI (May 2025 Alpha Preview):**
  * **Floating Window & Styling:** Summoned via a global hotkey as a tiny floating chat window over the macOS desktop; dynamically tinted with the user's desktop wallpaper colors to blend natively into macOS ([MacStories](https://www.macstories.net/stories/sky-for-mac-preview/)).
  * **Short Replies & Thread Interaction:** Replies stacked inside the compact floating window; users scrolled vertically through prior messages and used a two-finger swipe to delete a message and step back in the thread ([MacStories](https://www.macstories.net/stories/sky-for-mac-preview/)).
  * **Skyshots:** Holding down **both Command keys simultaneously** captured a "Skyshot" of the frontmost window containing **both an image screenshot and a textual representation of the window** (enabling deictic prompts like "do something with *this*") ([MacStories](https://www.macstories.net/stories/sky-for-mac-preview/)).
  * **Cursor Overlay (Pre-Acquisition Sky):** Not found in May 2025 public preview coverage; the dedicated autonomous AI cursor overlay appeared later in OpenAI's Codex/ChatGPT Computer Use and Skydive ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/)).
* **How Sky Read the Screen & Reached Apps:**
  * **Screen Reading:** Read contents of **any window (foreground or background)** using mature, existing macOS accessibility/window frameworks—working even on Firefox-based **Zen Browser**, which lacks Chromium JavaScript automation ([MacStories](https://www.macstories.net/stories/sky-for-mac-preview/)).
  * **App Reach:** Could **not** plug directly into Apple's private App Intents (restricted to Apple's Shortcuts app); instead offered "Hybrid Automation" where users combined LLM prompts with **Apple Shortcuts, AppleScript, shell scripts, and planned MCP tools** ([MacStories](https://www.macstories.net/stories/sky-for-mac-preview/)).
  * **Speed Notes:** Pre-acquisition Sky prioritized speed (e.g., testing GPT-4.1 / Claude without interleaved thinking steps between tool calls); exact millisecond latency figures for Sky were **not found** ([MacStories](https://www.macstories.net/stories/sky-for-mac-preview/)).

### 1.2 OpenAI Skydive (Shipped Dec 14, 2026)

Led by Ari Weinstein (Computer Use & Frontier Interfaces Lead) alongside Thibault "Tibo" Sottiaux, OpenAI shipped the successor to Sky as **Skydive** inside the ChatGPT desktop app for macOS on **December 14, 2026** (Windows marked "coming soon") ([OpenAI](https://openai.com/index/meet-skydive/), [MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [MarkTechPost](https://www.marktechpost.com/2026/12/15/openai-skydive-brings-real-time-voice-computer-use-to-chatgpt-on-mac/)).

* **UI Layout & Visual Elements:**
  * **Invocation & Floating Panel:** Triggered via global shortcut (default `Control + Space`), Dock shortcut, or an "Open Skydive" button in the ChatGPT sidebar ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [DataCamp](https://www.datacamp.com/blog/openai-skydive)). Renders a compact floating control panel at the **top-center** of the screen (draggable to top corners) plus a **floating blue orb** desktop indicator during active voice sessions ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [DataCamp](https://www.datacamp.com/blog/openai-skydive)).
  * **Cursor Overlay & Movement:** Operates the live desktop as the primary active pointer with its own distinct software cursor (distinct from OpenAI's background Computer Use feature, which has operated background windows with its own cursor since April 2026) ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [MarkTechPost](https://www.marktechpost.com/2026/12/15/openai-skydive-brings-real-time-voice-computer-use-to-chatgpt-on-mac/)). Users can configure mouse movement speed (including a slower "Deliberate" mode to follow clicks visually) and instantly interrupt/reclaim control by **moving their physical mouse, pressing `Esc`, or speaking over it** ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [DataCamp](https://www.datacamp.com/blog/openai-skydive)). Exact cursor interpolation curve/easing math: **not found**.
  * **On-Screen Annotations & Short Replies:** Draws live overlays—**circles, arrows, highlights, live scorecards, and short text callouts**—directly over macOS apps ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [MarkTechPost](https://www.marktechpost.com/2026/12/15/openai-skydive-brings-real-time-voice-computer-use-to-chatgpt-on-mac/)). Prioritizes fast on-screen short text replies over turn-by-turn spoken TTS readouts and allows fluid switching between voice and typed text mid-session ([DataCamp](https://www.datacamp.com/blog/openai-skydive)).
* **Architecture — Live Video + Audio Streaming (Not Turn-Based AX/Screenshot Loops):**
  * Powered by **GPT-6.1 Terra** in OpenAI's cloud, requiring macOS **Screen Recording**, **Accessibility**, and **Microphone** permissions ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [MarkTechPost](https://www.marktechpost.com/2026/12/15/openai-skydive-brings-real-time-voice-computer-use-to-chatgpt-on-mac/)).
  * Instead of turn-based `screenshot -> AX tree -> VLM -> click -> screenshot`, Skydive streams a **continuous live desktop video feed** and **raw voice audio tokens** directly into a single natively multimodal model that sees, listens, thinks, and acts in parallel ([OpenAI](https://openai.com/index/meet-skydive/), [MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/)).
  * **App Reach:** Acts via live OS-level GUI input (mouse/keyboard via Accessibility) across native and web apps (Chrome, Gmail, Photo Booth, QuickTime Player, Apple Shortcuts, TextEdit) rather than requiring per-app AppleScript/App Intents bindings ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/)).
* **Published Speed & Demos:**
  * **Speed Tiers:** OpenAI reports >10× baseline speedup; **Normal** tier up to **17× faster** than prior turn-based Computer Use; **Fastest** tier (GPT-6.1 Terra Fast, Pro $500 plan, capped at 2.7 hrs/week) up to **26× faster** ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [MarkTechPost](https://www.marktechpost.com/2026/12/15/openai-skydive-brings-real-time-voice-computer-use-to-chatgpt-on-mac/)).
  * **OSWorld 2.1:** Average task completion time dropped from **~11 minutes to ~2 minutes** at "similar" accuracy (exact OSWorld 2.1 accuracy score **not disclosed**) ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/), [MarkTechPost](https://www.marktechpost.com/2026/12/15/openai-skydive-brings-real-time-voice-computer-use-to-chatgpt-on-mac/)).
  * **Live Press Demo Details (Federico Viticci, Dec 2026):** (1) Opened Chrome and played *2048* in real time as Weinstein spoke "up"/"down"; (2) opened Gmail and clicked Compose *while* Weinstein was still saying "…and send an email", filling fields in <1 s; (3) scored live *Photo Booth* rock-paper-scissors via overlaid score annotations; (4) scrubbed a QuickTime video at superhuman speed to locate a frame of someone wearing sunglasses; (5) when Viticci spoke *"I want you to create a shortcut to get the latest items from the MacStories RSS feed"*, Skydive was already inside the Shortcuts editor mid-sentence ("uhm… to get the latest items…") and had found the RSS URL, built the shortcut, and hit Apple's permission prompt by the time he finished speaking ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/)).

### 1.3 Peer Products & Frameworks — One-Line Speed Tricks

| System | Primary Speed Trick | Source |
|---|---|---|
| **OpenAI Operator / ChatGPT Agent** | Runs in a cloud sandboxed VM fusing visual browser actions with a direct terminal, Python code execution, and API connectors to skip slow GUI loops for bulk work. | [OpenAI](https://openai.com/index/introducing-chatgpt-agent/) |
| **Anthropic Computer Use** | Versioned `computer_toolset` supports **batched multi-action `tool_use` blocks** per turn, a **`zoom` tool** (low-res overview + localized high-res crop), prompt caching, and fast-tier routing. | [Claude Docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool) |
| **Google Project Mariner / Gemini 2.5 Computer Use** | Browser-specialized model using a compact `0–999` normalized coordinate grid and parallel cloud VM execution for lower latency on Online-Mind2Web than generalist loops. | [Google DeepMind Blog](https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/) |
| **Microsoft Copilot Vision / UFO2** | Copilot Vision streams window pixels for zero-actuation live guidance; UFO2 pairs **native app COM APIs** (`xlwings`/`win32com`) + Windows UIA with **speculative multi-action planning** (cutting steps up to 51.5%). | [UFO2 arXiv:2504.14603](https://arxiv.org/abs/2504.14603) |
| **Perplexity Comet** | Local Chromium browser with privileged extension DOM injection + local Sidecar SPA, eliminating remote cloud-VM video/screenshot round-trip latency. | [Perplexity](https://www.perplexity.ai/comet) |
| **Simular Agent S2 / S3** | S2 splits planning from specialist Mixture-of-Grounding; S3 flattens hierarchy to a single worker + **hybrid GUI/Python-Bash code execution**, cutting completion time **62.4%** and LLM calls **52.3%** vs S2. | [Agent S2 arXiv:2504.00906](https://arxiv.org/abs/2504.00906), [Agent S3 arXiv:2510.02250](https://arxiv.org/abs/2510.02250) |
| **Browser Use** | Extracts a compact indexed DOM/accessibility element map (skipping raw pixel-only parsing where possible) and supports fast-model routing and trajectory replay. | [GitHub: browser-use](https://github.com/browser-use/browser-use) |
| **Stagehand (Browserbase)** | Auto-caches LLM-resolved selectors/actions (`cacheDir`) keyed by instruction + URL to replay deterministically **10–100× faster with 0 LLM tokens** on cache hits, healing via LLM only on DOM drift. | [Stagehand Docs](https://docs.stagehand.dev/v3/best-practices/deterministic-agent) |

---

## 2. Reading the Screen as Text vs. Images (Per OS, Latencies & Token Costs)

### 2.1 Native Accessibility Trees, CDP, and Vision Screen Parsers

| Method / Layer | Scope | Mechanism | Published / Reported Latency | Key Limitations & Caveats | Sources |
|---|---|---|---|---|---|
| **macOS `AXUIElement`** | macOS native + Electron/web | Cross-process Mach/IPC calls (`AXUIElementCopyAttributeValue` / `CopyMultipleAttributeValues`) | Individual IPC calls typically ~2–15 ms; deep trees or heavy WindowServer/multi-display loads can stall for hundreds of ms to seconds. Standardized cross-app full-tree benchmark: **not found**. | Electron/Chromium apps often require setting `AXManualAccessibility = true`; `AXUIElementRef` is not thread-safe; requires TCC Accessibility grant. | [Apple Developer Docs](https://developer.apple.com/documentation/applicationservices/axuielement) |
| **Windows UI Automation (UIA)** | Windows native + Win32/WPF/UWP/Chromium | Unmanaged COM (`IUIAutomation`) + **`IUIAutomationCacheRequest`** (`FindAllBuildCache`) | Uncached node-by-node traversal takes hundreds of ms to >1 s; batched `CacheRequest` drops local fetches to single-digit / tens of ms. In **UFO2**, UIA-only is the fast baseline; adding OmniParser-v2 adds **~1 s/step**. | Custom/owner-drawn/canvas/Electron controls can be invisible to UIA; UFO2's hybrid UIA + OmniParser-v2 recovers **9.9% (WAA) to 25.0% (OSWorld-W)** of UIA-only failures (Control Recovery Ratio). | [Microsoft Learn: UIA Caching](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-cachinguiautomationpropertiesandcontrolpatterns), [UFO2 arXiv:2504.14603](https://arxiv.org/html/2504.14603v2) |
| **Linux AT-SPI2 over D-Bus** | Linux GTK / Qt / Firefox / Chromium | D-Bus IPC (`org.a11y.atspi.*`), bounds via `Component.GetExtents` | Fast for small trees, but D-Bus IPC round-trips add overhead vs in-memory COM. Standardized cross-toolkit full-tree latency benchmark: **not found**. | **Major Wayland limit:** Wayland isolates global window positions, so `GetExtents` frequently returns window-relative coordinates, `(0,0)`, or `INT32_MIN` depending on compositor/toolkit (GTK3/GTK4/Qt); requires compositor-specific window-geometry bridges. | [atspi crate / Odilia](https://github.com/odilia-app/atspi) |
| **Chrome DevTools Protocol (CDP)** | Chromium / Electron / Chrome | `DOMSnapshot.captureSnapshot` (DOM + layout + computed styles) & `Accessibility.getFullAXTree` | Engineering reports cite ~15–60 ms on moderate pages (2.5k–5k nodes), spiking to 150–400 ms+ on >50k-node DOMs or large JSON transfers. Formal peer-reviewed cross-site benchmark: **not found**. | Browser/Electron only (requires `--remote-debugging-port` or browser extension `chrome.debugger`); requesting many `computedStyles` forces expensive style evaluation/reflow. | [Chrome DevTools Protocol Docs](https://chromedevtools.github.io/devtools-protocol/tot/DOMSnapshot/) |
| **OmniParser v2** | Universal (pure pixels) | Interactable icon detector (YOLOv8 AGPL or **`icon_detect_v3` YOLOv9-E MIT**) + fine-tuned **Florence-2** icon captioner | **60% faster than v1:** published avg **0.6 s/frame on NVIDIA A100**, **0.8 s/frame on single RTX 4090**. CPU-only latency: **not published**. | Requires a discrete GPU for sub-second latency; achieves **39.6%** avg accuracy on ScreenSpot-Pro; misses fine native semantics available in UIA/AX. | [OmniParser v2 HF Card](https://huggingface.co/microsoft/OmniParser-v2.0), [Microsoft Research Blog](https://www.microsoft.com/en-us/research/articles/omniparser-v2-turning-any-llm-into-a-computer-use-agent/), [arXiv:2408.00203](https://arxiv.org/abs/2408.00203) |
| **Small Screen-Parsing / Grounding VLMs** | Universal (pure pixels) | Compact 2B–7B VLMs: **ShowUI-2B**, **GUI-Actor-3B/7B**, **Holo1.5-3B/7B**, **Florence-2** | ShowUI-2B visual token selection drops **33%** redundant tokens for **1.4× speedup**; local 7B/8B models (UI-TARS / Qwen-VL via vLLM/Ollama) run ~200–400 ms/step on consumer GPUs (exact ms varies by GPU). | Requires local VRAM (4–16 GB) or fast edge GPU; best used as a System-1 coordinate grounder paired with a text/AX-first fast path. | [ShowUI arXiv:2411.17465](https://arxiv.org/abs/2411.17465), [GUI-Actor arXiv:2506.03143](https://arxiv.org/abs/2506.03143), [Holo1.5-7B HF](https://huggingface.co/Hcompany/Holo1.5-7B) |

### 2.2 Token Cost: Screenshot vs. Compact Text Description (Claude & Gemini)

#### Anthropic Claude Vision Token Cost
* **Formula:** Claude tiles images into **$28 \times 28$ pixel patches** ($\text{tokens} = \lceil w/28 \rceil \times \lceil h/28 \rceil$), superseding the older `(w * h) / 750` rule-of-thumb ([Claude Vision Docs](https://platform.claude.com/docs/en/build-with-claude/vision)).
* **Automatic Downscaling & Resolution Tiers:**
  * **Standard Tier** (models prior to Claude 4.7): caps long edge at **1,568 px** and **1,568 max visual tokens**. A `1920×1080` or `3840×2160` screenshot is downscaled to `1456×819 px` = **1,560 tokens** ([Claude Vision Docs](https://platform.claude.com/docs/en/build-with-claude/vision)).
  * **High-Resolution Tier** (Claude 4.7+ automatic): caps long edge at **2,576 px** and **4,784 max visual tokens**. A `1920×1080` screenshot stays unresized = **2,691 tokens**; a `3840×2160` 4K screenshot scales to `2576×1449 px` = **4,784 tokens** ([Claude Vision Docs](https://platform.claude.com/docs/en/build-with-claude/vision)).
* **Toolset Overhead:** Enabling Anthropic's built-in `computer_toolset` adds roughly **~4,500 input tokens** of tool definitions/prompt overhead (amortizable via prompt caching) ([Claude Computer Use Docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)).

#### Google Gemini Vision Token Cost
* **Gemini 2.x Default Tiling:** Images with both dimensions $\le 384\text{ px}$ cost a flat **258 tokens**. Larger images are cropped/scaled into **$768 \times 768$ px tiles** at **258 tokens per tile** (e.g., `1024×1024` = $2\times 2 = 4$ tiles = **1,032 tokens**; `1920×1080` = $3\times 2 = 6$ tiles = **1,548 tokens**) ([Gemini API Tokens](https://ai.google.dev/gemini-api/docs/tokens)).
* **Gemini 3+ `media_resolution` Parameter (Explicit Token Budgets per Image):** ([Gemini Media Resolution Docs](https://ai.google.dev/gemini-api/docs/media-resolution))
  * `MEDIA_RESOLUTION_LOW`: **280 tokens**
  * `MEDIA_RESOLUTION_MEDIUM`: **560 tokens**
  * `MEDIA_RESOLUTION_HIGH` (and `unspecified` default): **1,120 tokens**
  * `MEDIA_RESOLUTION_ULTRA_HIGH` (per-part only): **2,240 tokens**

#### Screenshot vs. Compact Pruned Text Representation

| Representation | Typical Input Tokens / Step | Capture Latency | Key Latency & Accuracy Trade-off |
|---|---:|---:|---|
| **Claude Standard Screenshot (`1080p` / `4K`)** | **1,560** | 50–300 ms | Downscaling blurs small UI text; full pixels resent each step unless pruned. |
| **Claude High-Res Screenshot (`1080p` / `4K`)** | **2,691 – 4,784** | 50–300 ms | Sharp UI text, but ~2–3× more visual prefill tokens (higher TTFT and cost). |
| **Gemini `medium` / `high` / `ultra_high`** | **560 / 1,120 / 2,240** | 50–300 ms | `low`/`medium` cheap for coarse state checks; `high`/`ultra_high` needed for dense text/clicking. |
| **Pruned Interactive AX/CDP Tree** (50–150 nodes × ~8–15 tok/node, e.g. `[14] btn "Subscribe" (840,512)`) | **~400 – 1,800** *(est. from node format)* | **5 – 60 ms** | Zero OCR errors, exact clickable bounds/labels, and **delta diffs** between steps shrink updates to ~50–200 tokens. Fails on unlabelled `<canvas>`/games/video players (e.g. YouTube's "Most Replayed" heatmap SVG path can be read via CDP DOM, whereas video frames require pixels). |

---

## 3. Input Injection, Screen Capture (Focus: GNOME Wayland), and Rust Ecosystem

### 3.1 Per-OS Capture & Injection Primitives

* **macOS:**
  * *Screen capture:* **ScreenCaptureKit** (`SCStream`, GPU-accelerated, low-overhead frame streaming, supports window/display exclusion so our floating overlay isn't captured) ([Apple ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit)). Requires Screen Recording TCC permission.
  * *Input injection:* **CoreGraphics** `CGEventPost` / `CGEventCreateMouseEvent` / `CGEventCreateKeyboardEvent`. Requires Accessibility TCC permission.
* **Windows:**
  * *Screen capture:* **Windows.Graphics.Capture** (`WGC`, Win10 1903+, supports borderless/cursor-control and window capture) or **DXGI Desktop Duplication** ([Microsoft WGC Docs](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture)).
  * *Input injection:* Win32 **`SendInput`** (must handle per-monitor DPI awareness and UIPI—cannot inject into elevated UAC windows from an unelevated process).
* **Linux — GNOME Wayland (Mutter):**
  * **Sanctioned Path (`xdg-desktop-portal` + `PipeWire` + `libei`):**
    1. Open a combined session via `org.freedesktop.portal.RemoteDesktop.CreateSession` ([RemoteDesktop Portal Spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)).
    2. Call `RemoteDesktop.SelectDevices` with `persist_mode` (`0` = none, `1` = app lifetime, `2` = persist until revoked) and a saved `restore_token` (v2+ of interface) ([RemoteDesktop Portal Spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)).
    3. **Critical Spec Gotcha:** For a combined RemoteDesktop + ScreenCast session, **do not pass `persist_mode`/`restore_token` to `ScreenCast.SelectSources()`**—persistence is managed *exclusively* by `RemoteDesktop.SelectDevices()` ([RemoteDesktop Portal Spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html), [ScreenCast Portal Spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html)).
    4. Call `RemoteDesktop.Start()`: after one-time user consent, it returns a **single-use rotating `restore_token`** (you must persist the newly returned token on *every* launch to avoid re-prompting) plus PipeWire stream node ID(s) ([ScreenCast Portal Spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html)).
    5. Call `RemoteDesktop.ConnectToEIS()` to get an Emulated Input Server (EIS) file descriptor for **`libei`** (`ei_setup_backend_fd()`). Once connected via EIS, legacy D-Bus `Notify*` methods must not be used ([RemoteDesktop Portal Spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)).
    6. Consume live compositor frames over **PipeWire** (zero-copy DMA-BUF or SHM buffers) ([Arch Wiki: PipeWire](https://wiki.archlinux.org/title/PipeWire)).
  * **`ydotool` / `/dev/uinput` Fallback (Pros & Pitfalls):**
    * Talks directly to Linux kernel `/dev/uinput` via `ydotoold`, bypassing Wayland portal consent dialogs, but requires `/dev/uinput` permissions (`input` group or root) ([ydotool GitHub](https://github.com/ReimuNotMoe/ydotool)).
    * **Coordinate Bug:** `ydotool mousemove --absolute` frequently breaks or mis-scales on Wayland multi-monitor and fractional-scaling desktops because a virtual `uinput` device has no knowledge of Mutter's logical display layout ([ydotool Issue Tracker](https://github.com/ReimuNotMoe/ydotool/issues)). Prefer **`RemoteDesktop` + `libei`** on GNOME Wayland.
  * **GNOME Shell D-Bus Limits:** `org.gnome.Shell.Eval` (arbitrary JS injection into GNOME Shell) has been locked behind `unsafe_mode` (disabled by default) since GNOME 41, and `org.gnome.Shell.Screenshot` is restricted to privileged system callers—meaning desktop agents cannot rely on Shell D-Bus shortcuts without a user-installed GNOME Shell extension.

### 3.2 Rust Crates Maturity Matrix (Verified via `crates.io` API, Dec 2026)

| Crate | Latest Version | Total / 90d Downloads | Last Updated | Role & Wayland / Cross-Platform Maturity | Repository |
|---|---:|---:|---|---|---|
| **`enigo`** | `0.6.1` | 4.73M / 1.76M | 2025-08-28 | Input simulation. Mature on Windows, macOS, Linux X11 (`x11rb`/`xdo`). Features `wayland`, `libei_tokio`, `libei_smol` exist but are **explicitly marked Experimental with known bugs** in README. | [enigo-rs/enigo](https://github.com/enigo-rs/enigo) |
| **`ashpd`** | `0.14.3` | 25.80M / 10.70M | 2026-11-21 | **Production-grade** async Rust `xdg-desktop-portal` client with first-class `remote_desktop`, `screencast`, `pipewire`, `global_shortcuts` features (supports `persist_mode`, `restore_token`, `connect_to_eis`). | [bilelmoussaoui/ashpd](https://github.com/bilelmoussaoui/ashpd) |
| **`reis`** | `0.7.1` | 847k / 649k | 2026-07-30 | Pure-Rust **`libei` / EIS** protocol client (`tokio`/`async-io`/`calloop`). The cleanest Wayland input injection backend when paired with `ashpd`. | [ids1024/reis](https://github.com/ids1024/reis) |
| **`pipewire`** | `0.10.1` | 4.79M / 2.86M | 2026-08-19 | Official freedesktop Rust bindings to PipeWire for low-latency continuous screen stream capture on Wayland. | [pipewire/pipewire-rs](https://gitlab.freedesktop.org/pipewire/pipewire-rs) |
| **`xcap`** | `0.10.2` | 3.72M / 1.76M | 2026-12-19 | Cross-platform one-shot & recording capture (`wgc` on Windows, ScreenCaptureKit/CG on macOS, X11). README marks **Linux Wayland `⛔`** ("not fully supported in some special scenarios"). | [nashaofu/xcap](https://github.com/nashaofu/xcap) |
| **`scap`** | `0.1.0-beta.1` | 96k / 58k | 2025-08-04 | Native streaming capture wrapping ScreenCaptureKit (macOS), Windows.Graphics.Capture (Windows), and PipeWire (Linux). Useful API design, but still early `0.1.0-beta.1`. | [helmerapp/scap](https://github.com/helmerapp/scap) |
| **`accesskit`** | `0.25.2` | 45.79M / 19.70M | 2026-10-25 | **Important distinction:** AccessKit is **provider-side** (for exposing *your own* Rust UI overlay to screen readers), **not** a client library for reading other desktop apps' trees. | [AccessKit/accesskit](https://github.com/AccessKit/accesskit) |
| **`atspi`** | `0.30.0` | 26.75M / 13.76M | 2026-05-06 | Mature async Rust AT-SPI2 D-Bus client (`proxies`, `connection`, `tokio`) maintained by the Odilia screen-reader project. | [odilia-app/atspi](https://github.com/odilia-app/atspi) |
| **`uiautomation`** | `0.26.0` | 1.28M / 659k | 2026-12-12 | Actively maintained ergonomic Rust wrapper for Windows UIA (`control`, `pattern`, `event`, `input`). For maximum speed (`IUIAutomationCacheRequest`), pair with official **`windows`** (`0.101.0`, 473.6M dl). | [leexgone/uiautomation-rs](https://github.com/leexgone/uiautomation-rs), [microsoft/windows-rs](https://github.com/microsoft/windows-rs) |
| **`objc2`** (+ subcrates) | `0.6.5` | 202.8M / 86.95M | 2026-10-05 | De-facto standard Rust Apple bindings: `objc2-core-graphics` (`0.3.2`, 93.8M dl), `objc2-screen-capture-kit` (`0.3.2`, 1.99M dl). Alternatively **`cidre`** (`0.30.1`, updated 2026-11-13) offers modern Apple framework wrappers. | [madsmtm/objc2](https://github.com/madsmtm/objc2), [yury/cidre](https://github.com/yury/cidre) |
| **`accessibility` / `accessibility-sys`** | `0.2.0` | 167k / 531k | 2025-03-22 | Thin macOS `AXUIElement` FFI bindings; functional but low release cadence—many Rust projects wrap `AXUIElement*` directly over `core-foundation` / `objc2`. | [eiz/accessibility](https://github.com/eiz/accessibility) |

**Linux GNOME Wayland Recommendation:** Use **`ashpd` + `reis` + `pipewire`** directly (rather than relying on `enigo`'s experimental `libei` flag or `xcap`'s partial Wayland support) so one combined `RemoteDesktop`+`ScreenCast` session gives persistent `restore_token` auth, zero-copy PipeWire frames, and reliable compositor-aware `libei` input.

---

## 4. Making Computer-Use Agents Fast

### 4.1 Published Per-Step Latency Breakdowns

* **Microsoft UFO2 (`arXiv:2504.14603`, Section 6.8, Fig. 24):** Profiles 5 phases per step—(1) Screenshot Capture, (2) Control Detection (UIA + OmniParser-v2), (3) Prompt Preparation/RAG, (4) **LLM Inference**, and (5) Action Execution. **LLM inference dominates at ~10 s/step** (with reasoning/frontier models like o1/GPT-4o); hybrid OmniParser-v2 adds **~1 s/step** over UIA-only, while deep OS integration cuts total steps by **up to 50%** (bringing average task time to ~1 minute) ([UFO2 arXiv:2504.14603](https://arxiv.org/html/2504.14603v2)).
* **Standard Cloud CUA Loop Breakdown:** Typical single-step budgets span **2.0–6.0+ s**: screenshot capture/encode (**100–300 ms**), network upload of prompt + history (**200–500 ms**), cloud VLM inference (**1,000–3,500+ ms**), OS actuation (**50–200 ms**), plus a **1,000–3,000 ms fixed post-action UI settle sleep** commonly hardcoded in harnesses like OSWorld ([OSWorld / CUA Latency Survey](https://arxiv.org/abs/2504.14603)).
* **Simular Agent S3 (`arXiv:2510.02250`):** Flattening Agent S2's manager-worker hierarchy into a single worker policy and adding hybrid **Python/Bash code execution** achieved a **62.4% reduction in average task completion time** and a **52.3% drop in LLM calls per task** vs. Agent S2, reaching **72.6% success on OSWorld** (surpassing the 72.36% human baseline) ([Agent S3 arXiv:2510.02250](https://arxiv.org/abs/2510.02250)).
* **OpenAI Skydive (Dec 2026):** Eliminating turn-based screenshot loops via continuous video/audio streaming cut **OSWorld 2.1** average task time from **11 minutes → 2 minutes** (10–26× faster action execution) ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/)).

### 4.2 Speculative & Parallel Action Execution

* **Speculative Multi-Action Planning (UFO2):** Predicts and validates a sequence of $N$ consecutive actions in a single LLM call using lightweight UIA control-state checks before each sub-action. Cuts Average Completion Steps (ACS) by **up to 10% on WAA** and **51.5% on OSWorld-W** at equivalent Success Rate ([UFO2 arXiv:2504.14603 Section 6.6](https://arxiv.org/html/2504.14603v2)).
* **Batched Tool Calls:** Anthropic's `computer_toolset` allows multiple chained `tool_use` blocks (e.g., `mouse_move` → `left_click` → `type` → `key(Return)`) in a single inference turn ([Claude Computer Use Docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)).
* **Mid-Utterance Speculative Prefix Execution:** Demonstrated by Skydive (opening Chrome/Gmail/Shortcuts *before* the user finishes speaking) ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/)). Reversible navigation/focus actions (launching browser, opening YouTube, focusing search bar) can execute on stable streaming ASR prefixes, overlapping 1–3 s of app/page load latency with human speech.

### 4.3 Action Caching & Workflow Replay

* **Agent Workflow Memory (AWM, Wang et al., `arXiv:2409.07429`):** Distills successful trajectories into reusable sub-task workflows stored in memory and injected at runtime, improving relative success rates by **+24.6% on Mind2Web** and **+51.1% on WebArena** while reducing the number of steps required ([AWM arXiv:2409.07429](https://arxiv.org/abs/2409.07429)).
* **Stagehand Auto-Caching (`cacheDir`):** Persists LLM-resolved actions/selectors keyed by `(instruction, start URL, options)`; subsequent runs execute deterministically via native browser selectors at **10–100× faster speed and 0 LLM tokens**, falling back to LLM self-healing only if selectors break ([Stagehand Docs](https://docs.stagehand.dev/v3/best-practices/deterministic-agent)).
* **Browser Use Deterministic Rerun:** Replays cached DOM actions/workflows to avoid paying multi-second LLM planning latency on repeated web patterns ([GitHub: browser-use](https://github.com/browser-use/browser-use)).

### 4.4 Small Fast Grounding Models & System 1 / System 2 Splits

| Model | Params / Backbone | Key Innovation | Published Grounding / Speed Evidence | Source |
|---|---|---|---|---|
| **ShowUI** | **2B** (Qwen2-VL base) | UI-Guided Visual Token Selection (models UI as connected graph to prune redundant patches) | **75.1%** zero-shot on ScreenSpot; drops **33%** redundant visual tokens → **1.4× speedup**. | [arXiv:2411.17465](https://arxiv.org/abs/2411.17465), [HF](https://huggingface.co/showlab/ShowUI-2B) |
| **GUI-Actor** (Microsoft) | **3B / 7B** (Qwen2-VL / Qwen2.5-VL; ~100M action head) | **Coordinate-free** `<ACTOR>` attention head proposes action regions in a **single forward pass** (no autoregressive coordinate token decoding) + verifier | **44.6** on ScreenSpot-Pro (7B w/ Qwen2.5-VL), beating UI-TARS-72B (38.1); works even with frozen VLM backbone. Exact ms latency: **not found**. | [arXiv:2506.03143](https://arxiv.org/abs/2506.03143) |
| **Holo1.5** (H Company) | **3B** (Qwen Res.), **7B** (Apache 2.0), **72B** (Qwen2.5-VL base) | Native high-res (up to `3840×2160`) UI localization + SFT & online GRPO RL | Top-tier open-weight ScreenSpot-V2 / ScreenSpot-Pro / WebClick localization; 3B used for edge prefill offloading (SPECTRA). Exact ms latency: **not found**. | [HF Holo1.5-7B](https://huggingface.co/Hcompany/Holo1.5-7B), [H Company Blog](https://www.hcompany.ai/blog/holo-1-5) |
| **UI-TARS-1.5 / UI-TARS-2** (ByteDance) | **7B** (1.5) up to larger multi-turn RL (2) | Native screenshot-to-action VLA; v2 unifies perception, reasoning, action, and memory via multi-turn RL | Strong OSWorld/WAA/WebVoyager/AndroidWorld results; local 7B/8B deployments via vLLM/Ollama reported at ~200–400 ms/step vs 800–1,500+ ms cloud. | [arXiv:2501.12326](https://arxiv.org/abs/2501.12326), [arXiv:2509.02544](https://arxiv.org/abs/2509.02544) |
| **OpenCUA** (XLANG Lab) | Open family up to **72B** | Trained on **AgentNet** (3 OSes, 200+ apps) with reflective long CoT | OpenCUA-72B reaches **~45.0%** on OSWorld-Verified. Exact per-step ms latency: **not found**. | [arXiv:2508.09123](https://arxiv.org/abs/2508.09123) |

* **System 1 / System 2 Planner-Executor Split:** Separates slow high-level semantic planning (**System 2**: the user's frontier CLI brain—Claude Code, Codex, Gemini CLI) from fast local execution/grounding (**System 1**: AX/CDP lookup, cached macro replay, or a local 2B–7B grounder like ShowUI-2B / GUI-Actor-3B / Holo1.5-3B). Exemplified by Agent S2's compositional generalist-specialist split ([arXiv:2504.00906](https://arxiv.org/abs/2504.00906)) and edge-cloud uncertainty routing like SPECTRA (Holo1.5-3B edge prefill check before cloud escalation).

### 4.5 Streaming Tool Calls (Acting on Partial JSON)

* **Anthropic Fine-Grained Tool Streaming:** Setting `eager_input_streaming: true` on a tool definition disables Anthropic's server-side JSON buffering/validation, streaming `partial_json` (`input_json_delta`) tokens immediately as the model generates them ([Claude Fine-Grained Tool Streaming Docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/fine-grained-tool-streaming)).
* **Actionable Win:** Using a streaming partial-JSON parser (e.g., Rust/Python `jiter` with `partial_mode='trailing-strings'`) allows the desktop executor to start moving the cursor, opening a URL, or streaming keystrokes **as soon as the first action fields arrive**, rather than waiting for the entire multi-action JSON array to close.

### 4.6 Streaming ASR, Semantic Turn Detection, and Addressee Detection

* **Smart Turn v3 / v3.2 (Pipecat / Daily):**
  * *Architecture & License:* Whisper Tiny encoder + shallow linear head (**8M params**), **8 MB INT8 ONNX** (CPU) or 32 MB FP32 (GPU), **BSD-2-Clause** (fully open weights, data, training code), **23 languages**, operates on **raw audio waveform** (captures prosody/intonation, no ASR lag) ([GitHub: pipecat-ai/smart-turn](https://github.com/pipecat-ai/smart-turn), [HF: smart-turn-v3](https://huggingface.co/pipecat-ai/smart-turn-v3)).
  * *Measured Inference Latency (including ~3 ms audio preprocessing):* **12.6 ms** on AWS `c7a.2xlarge` CPU, **15.2 ms** on `c8g.2xlarge`, **17.7 ms** on 6-core Modal CPU, **59.8 ms** on `c8g.medium`, and **3.3–6.6 ms** on NVIDIA L40S/L4/A100/T4 GPUs ([Daily Blog](https://www.daily.co/blog/announcing-smart-turn-v3-with-cpu-inference-in-just-12ms/)).
* **LiveKit Turn Detector:**
  * *Text-Based Open Weights (`livekit/turn-detector`):* Fine-tuned **Qwen2.5-0.5B-Instruct** quantized ONNX (<500 MB RAM on CPU, 14 languages, LiveKit Model License); **99.3% TPR / 87.0% TNR** on English, **+39.23%** relative gain on structured inputs (phone numbers/addresses) ([HF: livekit/turn-detector](https://huggingface.co/livekit/turn-detector)).
  * *Multimodal Audio + Context (`v1.1` & open-weight CPU `v1.1-mini`, Nov 2026):* `v1.1` listens to user audio *and* reads the agent's last message to disambiguate short answers ("Seven.") vs. mid-sequence pauses; cuts end-of-turn wait latency **15–34%** vs. `v1`. At a **5% false cut-off budget**, post-speech wait latency is **462 ms** (original 400-turn English set) and **810 ms** across all 2,288 turns (incl. short & non-native turns); audio-only CPU `v1.1-mini` hits **812 ms** (original) / **1,124 ms** (all) ([LiveKit Blog](https://livekit.com/blog/turn-detector-v1-1)).
* **Addressee Detection / Device-Directed Speech Detection (DDSD):**
  * Academic & industry work (Amazon Alexa / Apple ML at NeurIPS & ICASSP) uses streaming acoustic classifiers (ResLSTM/TCN) or lightweight multimodal adapters combining acoustic embeddings, 1-best ASR hypotheses, ASR uncertainty, and dialogue context to reject bystander/room speech before triggering downstream LLMs ([Amazon Science](https://www.amazon.science/), [NeurIPS](https://neurips.cc/)).
  * *Ecosystem Gap:* A mature, standalone open-source desktop DDSD checkpoint comparable to Smart Turn v3 was **not found**. Practical substitutes for a desktop agent: push-to-talk / hold-hotkey toggle, local wake-word (`openWakeWord`), or gating ambient speech via a tiny fast classifier/headset mic + short-window conversational lock after invocation.

---

## 5. Network-Path Speedups for Reaching Model APIs (Measured Evidence Only)

### 5.1 HTTP/2 Keepalive, Connection Pre-Warming, and DNS Prefetch

* **Cold vs. Warm Connection Savings:** A cold HTTPS request incurs DNS lookup + TCP 3-way handshake (1 RTT) + TLS 1.3 handshake (1 RTT) = **2+ RTTs** (~20–150+ ms depending on distance to edge) before the first HTTP byte is sent. Both `api.anthropic.com` and `generativelanguage.googleapis.com` support **HTTP/2** multiplexing and persistent keepalive connections, dropping steady-state transport setup overhead to ~0 ms on warm sockets ([Cloudflare Learning: HTTP/2](https://www.cloudflare.com/learning/performance/http2-vs-http1.1/)).
* **Implication for a Subprocess AI CLI Brain:** Because this project drives local CLIs (`claude`, `codex`, `gemini`) rather than raw API keys, **spawning a fresh CLI process per voice utterance is a severe hidden latency tax**: it pays Node/Python/binary startup + auth/config load + cold DNS/TCP/TLS + uncached system/tool prompt upload on every turn. Driving the CLI in a **persistent long-lived interactive/streaming JSON-RPC session** (keeping the CLI process and its internal HTTP/2 pool warm across utterances, plus OS-level DNS prefetch) captures the keepalive win automatically.

### 5.2 Proxy / VPN (Cloudflare WARP) Latency to Model APIs

* **Direct Measured Benchmarks for `api.anthropic.com` or `generativelanguage.googleapis.com` over Cloudflare WARP:** **Not found.** No rigorous published benchmark specifically measuring WARP on vs. off against those two endpoints was located.
* **Verified Endpoint Network Topology (Live DNS + ARIN RDAP Check, Dec 2026):**
  * `api.anthropic.com` resolves to `160.79.104.10` / `2607:6bc0::10` — Anthropic, PBC's own IP space (`160.79.104.0/21`, ARIN handle `NET-160-79-104-0-1` / AS399358) ([ARIN RDAP](https://rdap.arin.net/registry/ip/160.79.104.10), [Claude IP Addresses Docs](https://platform.claude.com/docs/en/api/ip-addresses)).
  * `generativelanguage.googleapis.com` resolves to `172.217.112.4–119.4` — Google's own global edge network (AS15169).
* **Measured General Evidence (WARP vs. Argo):**
  * **Client-side Cloudflare WARP (WireGuard VPN):** Adds tunneling encapsulation and an extra edge hop (~10–20 ms RTT overhead reported on well-peered ISPs); on broadband ISPs with direct metro peering to Google (AS15169), WARP is often **neutral or slower**. It only improves RTT when a user's local ISP suffers from poor/congested BGP transit peering ([Cloudflare WARP Docs](https://developers.cloudflare.com/warp-client/)).
  * **Server-side Cloudflare Argo Smart Routing (Different Product):** Independent global tests (SpeedVitals) measured **35%–40%+ average TTFB/latency reductions** via Argo's private backbone routing ([SpeedVitals Argo Review](https://speedvitals.com/blog/cloudflare-argo-review/)), but Argo is an origin-side CDN feature, not a client-side switch you can enable for third-party LLM APIs.
  * **Verdict:** Do **not** bundle or recommend WARP as a universal speedup; provide an optional diagnostic probe (`curl -w` / HTTP/2 keepalive TTFB check) only for users on poorly peered ISPs.

---

## 6. Phonon STT ("Phonon 2.5" / `fermion-research`)

Verified directly against PyPI (`fermion-research` `0.2.22`), Hugging Face model cards, GitHub (`fermionresearch/phonon`), and Fermion Research documentation (Dec 2026).

* **Source & Lineage:** Built by **Fermion Research** ([Homepage](https://fermionresearch.com), [GitHub](https://github.com/fermionresearch/phonon), [PyPI](https://pypi.org/project/fermion-research/), [HF Org](https://huggingface.co/FermionResearch)). Both Phonon-2.5 variants are low-bit quantized derivatives of NVIDIA's 2,508 MB **`nvidia/parakeet-tdt-0.6b-v3`** (0.60B params; Phonon-2 family stores encoder weights in ~2.1 bits using 5 learned levels + 6-bit tables, retaining punctuation, casing, and numerals) ([HF Phonon-2.5](https://huggingface.co/FermionResearch/Phonon-2.5), [Fermion Phonon-2 Page](https://www.fermionresearch.com/models/phonon-2/)).
* **Exact Sizes & Variants:**
  * **`Phonon-2.5`** (`phonon-2.5`, 25 European languages): **156.2 MB** download ([HF Phonon-2.5](https://huggingface.co/FermionResearch/Phonon-2.5)).
  * **`Phonon-2.5-English`** (`phonon-2.5-en`, English-only): **157.6 MB** download (**178 MB** on disk) ([HF Phonon-2.5-English](https://huggingface.co/FermionResearch/Phonon-2.5-English), [Fermion Speech Models Docs](https://www.fermionresearch.com/docs/speech-models/)).
  * *(Bonus in same package)* **`Phonon Nano`** (`phonon-nano`): **8.4 MB** pretrained English model with punctuation/casing, currently Apple Silicon GPU (Metal) in `pip` (other platforms via Phonon SDK) ([GitHub README](https://github.com/fermionresearch/phonon)).
* **Licences:**
  * **Phonon-2.5 & Phonon-2.5-English weights:** **`CC-BY-4.0`** (matching NVIDIA Parakeet base) ([HF Phonon-2.5](https://huggingface.co/FermionResearch/Phonon-2.5)).
  * **`fermion-research` CLI & repository code:** **`Apache-2.0`** ([HF Phonon-2.5](https://huggingface.co/FermionResearch/Phonon-2.5), [PyPI](https://pypi.org/project/fermion-research/)).
  * *(Caution)* **Phonon Nano** weights/engine are under `Fermion Community License 1.0` (free for personal/research/orgs <$1M revenue & <$1M funding; PyPI reflects this as `Apache-2.0 AND LicenseRef-Fermion-Community-1.0`) ([PyPI](https://pypi.org/project/fermion-research/)).
* **Streaming Support:** **Yes — native live streaming is built in!**
  * **CLI:** `fermion listen phonon-2.5` (live microphone dictation; supports `--hotwords` for up to **25 custom terms** like app names or channel names such as `"MKBHD"` with `--hotword-lambda`, default `2.0`) ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/)).
  * **WebSocket Streaming Server:** `fermion serve phonon-2.5` exposes OpenAI-compatible `POST /v1/audio/transcriptions` AND live WebSocket **`GET /v1/audio/stream`** (`ws://127.0.0.1:8000/v1/audio/stream`) ([Fermion Streaming API Docs](https://www.fermionresearch.com/docs/speech-streaming/)).
  * **Protocol & Cadence:** Send opening JSON `{"sample_rate": 16000, "format": "pcm_f32le"}` (or `pcm_s16le`), then raw binary 16 kHz mono PCM frames. Server emits JSON frames: `{"type": "partial"}` (whole in-flight hypothesis, **first partial after ~0.35 s of speech**, updating **~2×/s**), `{"type": "final"}` (after **~0.7 s of silence** or 30 s cap), and `{"type": "done"}`. Limit: **1 concurrent live stream** per server process (2nd gets close code `1013`); 90 s idle timeout (`1001`) ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/), [Fermion Streaming API Docs](https://www.fermionresearch.com/docs/speech-streaming/)).
* **Published WER Benchmarks:**
  * **25-Language FLEURS Average:** `Phonon-2.5` = **11.71% WER** (English 6.58%, Spanish 4.80%, German 6.67%, French 8.12%) — beating Parakeet Redux (12.18%) and full-precision 2,508 MB Parakeet TDT 0.6B v3 (13.26%) ([HF Phonon-2.5](https://huggingface.co/FermionResearch/Phonon-2.5)).
  * **Open ASR Leaderboard (7 English Test Sets Average):**
    * **`Phonon-2.5-English` (157.6 MB):** **4.82% WER** (LS clean `1.64`, LS other `3.56`, AMI `8.76`, Earnings-22 `6.22`, GigaSpeech `7.99`, SPGISpeech `3.31`, VoxPopuli `2.28`) — **beating full-precision 2.5 GB Parakeet TDT 0.6B v3 (`4.96%`)** ([HF Phonon-2.5-English](https://huggingface.co/FermionResearch/Phonon-2.5-English)).
    * **`Phonon-2.5` (156.2 MB, 25 langs):** **5.06% WER** (vs. `Phonon-2` at `5.21%`) ([HF Phonon-2.5-English](https://huggingface.co/FermionResearch/Phonon-2.5-English)).
* **Published Speed / Latency:**
  * Fermion docs state Phonon-2.5 and Phonon-2.5-English run at **about the same speed as Phonon-2** (a dedicated Phonon-2.5-only hardware throughput table was **not found**):
    * **M5 MacBook Air GPU (MLX):** **174× realtime** single-stream (decode time, warm model) ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/)).
    * **M5 MacBook Air Neural Engine (Core ML, Phonon-2 CoreML):** **606× realtime** ([Fermion Phonon-2 Page](https://www.fermionresearch.com/models/phonon-2/)).
    * **CPU (8 Zen 5 cores / 16 vCPU):** **143× realtime** (x86-64 SSE4.1+ with AVX2/AVX-512 VNNI/AMX fast tiers; ARM64 NEON with dotprod/i8mm tiers) ([Fermion Phonon-2 Page](https://www.fermionresearch.com/models/phonon-2/), [CPU Docs](https://github.com/fermionresearch/phonon/blob/main/docs/cpu.md)).
    * **NVIDIA H100 (batch 128):** **6,680× realtime** ([Fermion Phonon-2 Page](https://www.fermionresearch.com/models/phonon-2/)).
    * **Cold Start Caveat:** First command loads engine in **10–40 s** → **must run as a persistent local daemon** (`fermion serve`) ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/)).
    * **Streaming Latency:** First partial hypothesis at **~0.35 s** of speech; updates ~every **0.5 s** (2 Hz); finalizes after **~0.7 s** silence ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/)).
* **How to Install (Python ≥ 3.10):** ([PyPI](https://pypi.org/project/fermion-research/), [CPU Docs](https://github.com/fermionresearch/phonon/blob/main/docs/cpu.md))
  * *Linux CPU (skipping huge CUDA torch wheel):* `pip install --no-deps torch --index-url https://download.pytorch.org/whl/cpu && pip install fermion-research`
  * *Windows / Intel Mac CPU:* `pip install fermion-research`
  * *Apple Silicon (MLX GPU):* `pip install "fermion-research[mlx]"`
  * *Docker CPU (`amd64`/`arm64`):* `docker run --rm -p 8000:8000 -v phonon-cache:/home/phonon/.cache ghcr.io/fermionresearch/phonon-cpu:2.0.12 serve phonon-2.5`

---

## 7. Ranked Top 10 Ideas Most Likely to Cut End-to-End Latency for This Project

*Target scenario: continuous voice command ("open YouTube… go to MKBHD's channel… his latest video… jump to the most replayed part") completing within ~1–2 s of speech end, driven by a local AI CLI subprocess.*

1. **Keep the AI CLI Subprocess and Phonon STT Server Permanently Warm (Zero Cold-Start Architecture)**
   * *Why #1:* Spawning a CLI process per utterance pays process startup + auth + cold DNS/TCP/TLS (2+ RTTs, 20–150+ ms) + uncached system/tool prompt (~4,500+ tokens on Claude CUA), while Phonon's cold engine load is **10–40 s** ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/), [Claude Computer Use Docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)). Running `fermion serve` + a persistent streaming CLI session keeps HTTP/2 sockets, KV/prompt caches, and STT weights hot in memory.
2. **Speculative Mid-Utterance Prefix Execution (Act *While* the User Is Still Speaking)**
   * *Evidence:* OpenAI Skydive starts acting mid-sentence (launching Chrome/Shortcuts before the speaker finishes), cutting OSWorld 2.1 task time **5.5×** (11 min → 2 min) ([MacStories](https://www.macstories.net/stories/openais-skydive-redefines-computer-use-again/)). Phonon-2.5 emits its first partial transcript at **~0.35 s** (updating 2×/s) ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/)). Executing safe, reversible navigation prefixes (e.g., launching YouTube on `"open YouTube..."`) overlaps 1–3 s of app/page load with the user's remaining words.
3. **Hybrid Programmatic / URL / CDP / Shell Execution Over Raw GUI Clicking**
   * *Evidence:* **Agent S3** cut average task completion time by **62.4%** and LLM calls by **52.3%** by mixing GUI actions with direct Python/Bash execution ([Agent S3 arXiv:2510.02250](https://arxiv.org/abs/2510.02250)); **UFO2** cut steps up to **50%** via native app APIs ([UFO2 arXiv:2504.14603](https://arxiv.org/html/2504.14603v2)). Navigating directly to `https://youtube.com/@mkbhd/videos` via CDP/CLI or inspecting YouTube's SVG heatmap `<path>` via CDP turns a 6-step click sequence into 1–2 instant programmatic calls.
4. **Text-First Screen Perception (CDP / AX / UIA / AT-SPI2) with Delta Diffs & On-Demand Vision Fallback**
   * *Evidence:* Native UIA (`CacheRequest`) and CDP (`DOMSnapshot`/`getFullAXTree`) extract structured interactive trees in **~5–60 ms** vs. **600–800 ms** for GPU OmniParser-v2 ([OmniParser v2 HF](https://huggingface.co/microsoft/OmniParser-v2.0)) and **1,560–4,784 visual tokens/frame** on Claude ([Claude Vision Docs](https://platform.claude.com/docs/en/build-with-claude/vision)). Sending pruned interactive nodes (~400–1,200 tokens) or state diffs (~50–200 tokens) slashes prefill tokens and TTFT; fall back to screenshots (Gemini `low`/`medium` = 280–560 tokens, or cropped high-res) only for canvas/video/unlabelled apps.
5. **Speculative Multi-Action Batching per Inference Turn**
   * *Evidence:* LLM inference is the #1 bottleneck (**~1–10 s/step** in UFO2/cloud CUAs) ([UFO2 arXiv:2504.14603](https://arxiv.org/html/2504.14603v2)). **UFO2's** speculative multi-action execution (planning $N$ sequential actions in one turn with local control-state validation before each click) cut steps by **up to 51.5% on OSWorld-W** with no accuracy loss; Anthropic's batched `tool_use` enables the same pattern natively ([Claude Computer Use Docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool)).
6. **Deterministic Action Caching & Workflow Memory Replay**
   * *Evidence:* **Stagehand's** auto-caching replays cached browser workflows **10–100× faster with 0 LLM tokens** on cache hits ([Stagehand Docs](https://docs.stagehand.dev/v3/best-practices/deterministic-agent)); **Agent Workflow Memory** cuts steps while lifting WebArena relative success **+51.1%** ([AWM arXiv:2409.07429](https://arxiv.org/abs/2409.07429)). Caching parameterized desktop/browser skills (e.g., "YouTube → channel → latest video → seek to max heatmap Y-peak") eliminates frontier LLM calls entirely for repeated patterns.
7. **Event-Driven UI Settle Detection Instead of Fixed Post-Action Sleeps**
   * *Evidence:* Standard CUA harnesses hardcode **1–3 s/step** of post-action sleeps waiting for renders/animations ([UFO2 arXiv:2504.14603](https://arxiv.org/html/2504.14603v2)). Watching **PipeWire/ScreenCaptureKit/WGC frame-change diffs**, CDP load/mutation events, or OS accessibility focus/property events lets the loop advance in **50–200 ms** as soon as the UI actually settles.
8. **System 1 / System 2 Split (Fast Local Grounder / Fast Tier + Frontier CLI Brain)**
   * *Evidence:* Cloud frontier reasoning takes 1–10 s/step, whereas local 2B–7B grounders (**ShowUI-2B** with 1.4× token-pruning speedup, **GUI-Actor-3B/7B** coordinate-free single forward pass beating UI-TARS-72B on ScreenSpot-Pro, **Holo1.5-3B**) run in ~200–400 ms locally ([ShowUI arXiv:2411.17465](https://arxiv.org/abs/2411.17465), [GUI-Actor arXiv:2506.03143](https://arxiv.org/abs/2506.03143), [HF Holo1.5-3B](https://huggingface.co/Hcompany/Holo1.5-3B)). Let the CLI brain emit semantic targets (`click("latest video")`) and resolve pixel coordinates locally without a second cloud round-trip.
9. **Fine-Grained Streaming Tool-Call Execution (Partial JSON Pipeline)**
   * *Evidence:* Anthropic's `eager_input_streaming: true` eliminates server-side JSON buffering, streaming `partial_json` tokens immediately ([Claude Fine-Grained Tool Streaming Docs](https://platform.claude.com/docs/en/agents-and-tools/tool-use/fine-grained-tool-streaming)). Parsing tool arguments incrementally lets the agent begin pointer animation, URL navigation, or typing **before** the LLM finishes emitting the full turn response.
10. **Audio-Native Low-Latency Semantic Turn Detection + Phonon Hotwords**
    * *Evidence:* Replacing static 700–1,500 ms silence timers with **Smart Turn v3** (8 MB ONNX, **12.6 ms** CPU inference on raw audio) or **LiveKit Turn Detector v1.1** (**15–34% lower** end-of-turn wait latency at 5% false cut-off, **462 ms** on standard English turns) cuts dead air after the user stops speaking without false interruptions ([Daily Blog](https://www.daily.co/blog/announcing-smart-turn-v3-with-cpu-inference-in-just-12ms/), [LiveKit Blog](https://livekit.com/blog/turn-detector-v1-1)). Pairing this with **Phonon-2.5 hotwords** (up to 25 active app/channel/proper-noun terms) prevents misheard targets ("MKBHD") that would otherwise trigger multi-second recovery loops ([Fermion Speech Docs](https://www.fermionresearch.com/docs/speech/)).
