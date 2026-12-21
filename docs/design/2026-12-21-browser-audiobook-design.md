# PDF 2 Audio v2 — Design

Date: 2026-12-21
Status: approved

## 1. What this is and why

A rewrite of an old Django PDF-to-MP3 converter. The old version pulled text out of
a PDF with PyPDF2 and ran the operating system's robot voice over it inside a single
web request: no progress, no chapters, no cleanup, and long books timed out.

v2 is a **local-first web app**. Everything runs in the visitor's browser: document
parsing, a neural text-to-speech voice, a background job queue, and audio storage.
No file ever leaves the device, and there is no server to pay for or attack. It
ships as static files on Cloudflare Pages.

The goal is a **portfolio piece that shows senior engineering**: a Rust core compiled
to WebAssembly, a priority job scheduler, content-addressed caching, crash-safe
resumable work, parsers that are fuzzed, and a polished Apple-style interface.

## 2. Goals, non-goals, anti-goals

**Goals**
- Turn PDF, EPUB, DOCX, TXT, Markdown and HTML into natural-sounding audio, fully
  in the browser.
- Start playing within seconds, even for a 600-page book (play-ahead generation).
- Survive closing the tab: finished audio and job state persist and resume.
- Produce a chaptered audiobook file you can download.
- A soft-UI / neumorphic, Apple-like interface with real squircles and spring
  animations, in light and dark themes.
- `pnpm build` on this machine produces a `web/dist` folder that can be deployed
  to Cloudflare Pages as-is.
- A README a non-specialist can follow, with screenshots and diagrams.

**Non-goals (for v2)**
- Any backend: no accounts, uploads, server queues or paid voice APIs. A server
  mode (Go API + Rust worker) is a possible later phase that would reuse the Rust
  core. It is out of scope here.
- AI language-model rewriting of tables and equations.
- Native mobile apps.

**Anti-goals (failure even if it "works")**
- Neumorphism that hurts readability. Soft shadows are decoration; text and
  controls must still meet WCAG AA contrast.
- A janky interface while audio is generating. Synthesis and parsing never run on
  the main thread.
- Any network request that carries document content. After page load the only
  network traffic is fetching voice models and, if it can't be self-hosted, the
  pinned ONNX Runtime WASM build (see 3).
- Claiming protections the app doesn't have (for example "virus scanned").

## 3. Constraints

- **Hosting is Cloudflare Pages:** static files only, with a 25 MiB per-file
  limit. Voice models (tens of MB or more) therefore can't be bundled. They are
  fetched from the Hugging Face CDN on first use and cached by the browser.
- **Cross-origin isolation:** multithreaded WASM (ONNX Runtime) needs
  `SharedArrayBuffer`, which needs `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: credentialless` (or `require-corp`). These are set
  in a `_headers` file in `dist`. Remote model fetches must still work under COEP.
- **Browser support:** current Chrome, Edge, Safari and Firefox. WebGPU is used
  when available, with a WASM (CPU) fallback. Features a browser lacks (such as
  WebCodecs AAC encoding) degrade gracefully instead of breaking.
- **ONNX Runtime files:** self-hosted in `dist` when each file fits under the
  25 MiB limit. Any build that doesn't fit (likely the WebGPU one) loads from
  jsDelivr at a pinned version, which is allowed in the CSP. *(Builder's call.)*
- **Language:** v2 is English-only. The core keeps language as a field on the
  document, so other languages can be added later. *(Builder's call.)*
- **License: GPL-3.0.** The free voice engines depend on espeak-ng (GPL-3.0)
  for pronunciation, so the project uses the same license. A `LICENSE` file and
  a third-party notices section in the README list every bundled model and
  library with its license. *(Owner's decision.)*
- **Toolchain available locally:** Rust 1.99, wasm32-unknown-unknown target,
  wasm-pack 0.15, Node 24, pnpm 12.
- **The owner runs every git write**, including tags and removals. The builder
  prepares the changes and hands over the exact commands. The old Django code is
  removed from `main` and kept only through the `v1-django` tag. *(Builder's call.)*
- **The owner commits and pushes.** Work is delivered in stages. Each stage ends
  with green tests, a review pass, and a suggested commit message.

## 4. Approaches considered

1. **Go API + Rust worker + Redis/Postgres** (queue, transactional outbox, SSE,
   ClamAV, rate limiting). The strongest backend story, but it needs a VPS, ongoing
   cost, abuse protection for paid APIs, and DDoS defense.
2. **FastAPI + Python workers.** Fastest to build, but the weakest engineering
   signal, and too close to the old project.
3. **Local-first, frontend-only, Rust core in WASM. Chosen.** No running cost,
   privacy by design, nothing on a server to attack, and still a deep engineering
   story (scheduler, caching, workers, WASM, fuzzing). The trade-offs: a one-time
   model download, speed that depends on the device, and the tab must stay open
   while generating.

The owner chose 3, with 1 kept as a possible future "server mode".

## 5. Architecture

```
┌──────────────────────── Browser tab ────────────────────────┐
│ Main thread: React UI, player, scheduler front              │
│      │  postMessage (typed, versioned messages)             │
│      ├──▶ Ingest worker:  pdf.js + Rust core (WASM)         │
│      │      parse → clean → segment → chapters → sentences  │
│      ├──▶ Synth worker(s): TTS engine (Kokoro / Piper)      │
│      │      sentence text → PCM audio                       │
│      └──▶ Export worker: encode + mux → .m4b / fallback     │
│                                                             │
│ Storage: IndexedDB (library, sentences, jobs, positions)    │
│          OPFS (audio chunk files, content-addressed)        │
│ Service worker: offline app shell, model cache              │
└─────────────────────────────────────────────────────────────┘
```

### 5.1 Repository layout
- `crates/core`: Rust library. Format detection, EPUB/DOCX/HTML/MD/TXT parsing,
  layout cleanup for PDF text, sentence segmentation, chapter detection, smart-skip
  classification, pronunciation rules, and content hashing. Pure logic with no
  browser APIs, so it is unit-tested and fuzzed natively.
- `crates/core-wasm`: thin `wasm-bindgen` wrapper exposing the core to JS.
- `crates/core/fuzz`: `cargo-fuzz` targets for every parser.
- `web/`: Vite + React + TypeScript app. Workers live in `web/src/workers`.
- Root `pnpm` workspace. `pnpm build` runs `wasm-pack build` and then
  `vite build`. Output goes to `web/dist`, including `_headers`.
- `docs/`: this design, architecture diagrams, README images.

### 5.2 Ingestion
- **Detection:** by magic bytes, never by file extension. Unknown types are
  rejected with a clear message.
- **PDF:** pdf.js extracts positioned text items per page (in the ingest
  worker). The Rust core receives those items and reconstructs reading order,
  joins hyphenated line breaks, and detects repeated headers, footers and page
  numbers by their position and repetition across pages. Chapters come from the
  PDF outline when present, otherwise from heading heuristics (font size and
  position). A PDF with no text layer is detected and reported as "scanned PDF,
  not supported yet". OCR is a stretch goal.
- **EPUB / DOCX:** parsed in Rust (zip + XML). EPUB chapters come from the
  spine and table of contents, DOCX chapters from heading styles. Cover images
  are extracted for the library view.
- **HTML / Markdown / TXT:** converted to text only, never rendered as live HTML.
- **Output:** a `Document` made of `Chapter`s made of `Sentence`s, each with a
  stable id, the text to speak, a reference back to the source position, a kind
  (`body`, `dialogue`, `footnote`, `heading`), and a skip flag (table of contents,
  references, index, repeated header).

### 5.3 Voice engines
One TypeScript interface, `TtsEngine`, with `load()`, `voices()` and
`synthesize(text, voice, speed) → Float32Array PCM + sampleRate`.
- **Kokoro (default, "Natural"):** kokoro-js on WebGPU when available, WASM
  otherwise.
- **Piper ("Fast"):** via vits-web. Lighter and quicker, and a better fit for
  low-end devices. Confirm the license of the package version used.
- **Web Speech API ("Instant"):** live playback only. It cannot be captured or
  exported, and the interface says so.
On first use, a short device benchmark measures real-time factor (seconds of
audio produced per second of work) and recommends an engine.

### 5.4 Scheduler (the core feature)
- The unit of work is one sentence (long sentences are split at clause
  boundaries).
- Each unit's **cache key** is a hash of the normalized text after pronunciation
  rules, plus voice, engine id and engine version. Speed is **not** in the key:
  audio is always made at 1× and speed is applied at playback (5.5). Audio is stored in OPFS
  under that key, so identical sentences are synthesized once, and a pronunciation
  change invalidates only the sentences it affects.
- **Priority** comes from distance ahead of the playhead. A look-ahead window
  (for example the next N seconds of estimated audio) is filled first, then the
  rest of the current chapter. By default generation stops a few chapters ahead
  of the playhead. "Prepare whole book" (also triggered by export) queues the rest.
  *(Builder's call: it limits battery and storage use on long books.)* A seek or
  chapter jump reprioritizes immediately. Work already in flight is allowed to
  finish.
- **Backpressure:** the synth pool size adapts to the device (one worker for
  WebGPU, a small number for WASM based on `hardwareConcurrency`). The queue never
  floods the workers.
- **In-flight deduplication:** two requests for the same cache key share one
  synthesis. This is the in-browser equivalent of cache-stampede prevention.
- **Crash safety:** job state is in IndexedDB, and a unit is marked done only
  after its audio is durably written. On reload, unfinished units go back in the
  queue. The Web Locks API stops two tabs from working on the same book at once.
  The Screen Wake Lock API is requested while generating.
- **Storage budget:** call `navigator.storage.persist()`, show usage in
  Settings, and evict the least-recently-played books' audio first when the
  quota is near. Text and positions are kept, so evicted audio regenerates on
  demand.
- **Failure handling:** a unit that fails is retried a bounded number of times,
  then marked failed and shown in the UI, without stalling the rest of the book.

### 5.5 Playback
- Playback goes through an `<audio>` element fed by Media Source Extensions,
  appending encoded chunks in order (with a stitched-blob fallback where MSE is
  missing, such as older iOS). This gives gapless playback, keeps playing with
  the screen locked or the tab in the background (including iOS Safari), and
  provides native pitch-preserving speed from 0.5× to 3× (`preservesPitch`).
  Sentence timings are in media time, so read-along needs no scaling.
  Background generation may be throttled by the browser, which is why the
  look-ahead runs ahead of the playhead. *(Builder's call, settles speed and
  background play together.)*
- **Read-along:** because each sentence is its own chunk, exact sentence
  timings are known for free. The text view highlights the current sentence and
  auto-scrolls. Tap any sentence to jump there.
- Media Session API for lock-screen and keyboard media controls.
- Position is saved per book. Time remaining is shown at the current speed.
- Sleep timer: a set number of minutes, or "end of chapter".

### 5.6 Listening features
1. **Play-ahead:** listen within seconds of opening a book (5.4).
2. **Read-along highlight and tap-to-seek** (5.5).
3. **Pronunciation fixer:** a per-book list of "say X as Y" rules. Saving one
   regenerates only the sentences that contain the word. A list of suggestions
   surfaces likely problem words (all-caps acronyms, rare proper nouns).
4. **Smart skip:** the table of contents, references, index and running
   headers are skipped by default, with a per-section toggle.
5. **Multi-voice:** dialogue in quotation marks can use a second voice, and
   footnotes become short asides in a softer voice, placed at the end of the
   sentence that references them. Asides are for EPUB and DOCX, where footnotes
   are marked up. In PDFs, footnote text is detected and skipped.
   *(Builder's call.)*
6. **Export:** a chaptered `.m4b` (AAC via WebCodecs, with an MP4 muxer that
   writes chapter markers) where the browser supports it. Otherwise a ZIP with one
   audio file per chapter. Export runs in its own worker with progress.

### 5.7 Smaller touches
- Drop a file anywhere on the page, or paste text from the clipboard.
- A library with covers (the EPUB cover, or a render of a PDF's first page) and
  per-book progress rings.
- A breathing orb visualizer driven by the live audio level.
- Keyboard shortcuts: space to play/pause, J/K for previous/next sentence,
  arrow keys to skip 15 seconds. A `?` overlay lists them all.
- A "0 bytes uploaded" privacy indicator that is backed by the real fact that
  the app sends no document data.
- An installable PWA that works offline after the first visit (once a voice model
  is cached).

## 6. Interface

- **Style:** soft UI / neumorphism. Surfaces are raised and pressed with paired
  light and dark shadows on a tinted base color, with Apple-like typography (the
  system font stack: SF Pro on Apple devices, falling back to Inter), generous
  spacing, and restrained color with one accent.
- **Squircles:** CSS `corner-shape: squircle` where supported, with an SVG mask
  or clip-path fallback generated from a superellipse, so corners are continuous
  curves in every browser. Implemented once as a reusable primitive.
- **Motion:** Motion (formerly Framer Motion) springs for layout changes,
  presses, sheets and the player. `prefers-reduced-motion` turns movement into
  fades.
- **Themes:** light and dark, following the system by default, with a toggle.
- **Accessibility:** WCAG AA contrast on all text and controls, visible focus
  rings, full keyboard operation, ARIA labels on icon buttons, and live-region
  announcements for job progress.
- **Main screens:** Library (drop zone + book grid), Book (chapters, read-along
  text, player dock), Settings (engine, voices, benchmark, storage usage, clear
  data).

## 7. Security (frontend-only threat model)

The realistic threat is a malicious document crafted to crash, hang or exploit the
parser, or to inject script through HTML content.
- Size caps per format, page-count caps, and per-sentence length caps.
- **Zip bombs:** EPUB and DOCX are zip archives. Total decompressed bytes, entry
  count and per-entry ratio are capped before extraction completes.
- **XML:** no external entities, no DTD processing, and limits on depth and size.
- Parsing runs in workers. A runaway parse is killed by a watchdog timeout
  without freezing the UI.
- Document text is only ever rendered as text, never as HTML.
- A strict Content-Security-Policy in `_headers`: same-origin scripts plus
  `wasm-unsafe-eval`, and `connect-src` limited to self and the model CDN.
- Parsers are fuzzed with `cargo-fuzz`, and fixed crashers become regression
  tests.
- Dependency audits: `cargo audit` and `pnpm audit` in CI.
- No virus scanning. Files never leave the device and are never executed, so the
  README explains why ClamAV doesn't apply to this design.

## 8. Quality and review

- Rust: unit tests, property tests (`proptest`) for segmentation and cleanup,
  fuzz targets, and `clippy` with warnings treated as errors.
- TypeScript: Vitest unit tests for the scheduler, cache keys and storage. Strict
  `tsc`. ESLint.
- End-to-end: Playwright against the built `dist`, with fixture documents for
  each format. Covers drop → play-ahead playback → reload → resume → export. TTS
  is stubbed in E2E so tests are deterministic, with one real-engine smoke test.
- CI: GitHub Actions runs everything above and builds `dist` on every push.
- Every stage ends with tests passing, a code review pass, and a suggested commit
  message for the owner.

## 9. Delivery stages (to be refined in the implementation plan)

0. **Reset and skeleton:** tag the old Django version `v1-django`, remove it, set
   up the `.gitignore`, the pnpm workspace, the Rust crates and the Vite app. The
   build produces a `dist` with `_headers`.
1. **Rust core, text:** format detection, TXT/MD/HTML/EPUB/DOCX parsing,
   cleanup, segmentation, chapters, smart-skip flags. Tests and fuzz targets.
2. **PDF ingestion:** the pdf.js worker plus Rust layout cleanup (headers,
   footers, hyphenation, reading order, outline chapters, scanned-PDF detection).
3. **Voice engines:** the `TtsEngine` interface, Kokoro, Piper, Web Speech, and
   the device benchmark.
4. **Scheduler and storage:** priority queue, cache keys, OPFS/IndexedDB, in-flight
   deduplication, crash-safe resume, Web Locks, Wake Lock.
5. **Player:** gapless playback, speed, read-along highlight, tap-to-seek, Media
   Session, saved position, sleep timer.
6. **Interface:** design system (tokens, squircle primitive, neumorphic surfaces,
   motion) and the Library, Book and Settings screens.
7. **Listening features:** pronunciation fixer, multi-voice, footnote asides,
   smart-skip toggles.
8. **Export:** M4B with chapters, plus the ZIP fallback.
9. **PWA and hardening:** service worker, offline mode, CSP, parser limits,
   watchdog, fuzzing in CI.
10. **Quality and launch:** Playwright E2E, CI workflow, README with screenshots and
    diagrams, Cloudflare Pages deploy guide.

Later, optional: OCR for scanned PDFs (tesseract.js) and the server mode.

## 10. Left to the builder

- The exact libraries for zip/XML parsing in Rust, the MP4 muxer, and IndexedDB
  wrappers, chosen for maintenance status, bundle size and license.
- Look-ahead window size, worker pool sizing and retry counts, tuned by
  measurement.
- Heuristic thresholds for headers, footers and headings.
- The exact visual tokens (colors, shadow offsets, radii, spring constants),
  within the style described in section 6.
