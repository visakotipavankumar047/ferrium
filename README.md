# Ferrum

**Local-native document intelligence, VectorDB, SQLite persistence, and transparent RAG engine in pure Rust.**

Ferrum is a single-user desktop application (`egui` / `eframe`) and CLI built on an acyclic 9-crate Rust workspace. It ingests local PDF and UTF-8 TXT/MD documents, stores normalized text, provenance, conversations, evaluations, and vector BLOBs in embedded SQLite, builds in-memory and snapshotted retrieval indexes from scratch (Exact Cosine KNN, HNSW, BM25, Hybrid RRF, and MMR), and calls OpenAI exclusively for embeddings and grounded answer generation with `[S#]` page-level citations.

---

## Core Principles

- **Local-first:** Source files, extracted pages, chunks, vectors, SQLite database, chat history, and evaluation runs live on local disk (`./data/`). Only selected query text and retrieved evidence excerpts are sent to OpenAI (`store: false`).
- **Evidence-first:** Every factual claim must cite an active `[S#]` source belonging to the selected collection. Missing or invented citations mark the answer `Unverified`; empty evidence produces `InsufficientEvidence` without calling the generator.
- **Explainable retrieval:** Dense rank, sparse BM25 rank, fused RRF score, local retrieval latency (`ms`), embedding latency, and generation latency are exposed separately.
- **Non-blocking native UI:** `eframe` renders at interactive frame rates using `mpsc` command/event channels; SQLite, file I/O, PDF parsing, and index construction run on Tokio's blocking pool or async tasks with `CancellationToken` support.

---

## Workspace Architecture & Dependency DAG

```text
ferrum/
├── Cargo.toml                     # Workspace manifest (Edition 2024, default: ferrum-desktop)
├── .env.example                   # Environment variable names (no secrets)
├── .gitignore                     # Ignores /target, .env, /data, /logs, *.db*
└── crates/
    ├── ferrum-types               # Domain models, UUID IDs, AppConfig, FerrumError (0 app deps)
    ├── ferrum-ingest              # PDF (lopdf) & UTF-8 TXT/MD loader, SHA-256, NFC, chunker, OCR hook
    ├── ferrum-index               # VectorDB: Exact KNN, HNSW + snapshot, BM25, RRF, MMR
    ├── ferrum-store               # SQLite (rusqlite bundled, WAL, 15 tables), BLOB codec, recovery
    ├── ferrum-openai              # OpenAI /embeddings & /responses, SSE framer, retries, MockProvider
    ├── ferrum-rag                 # Async coordinator, ingestion/retrieval pipelines, prompt, citations
    ├── ferrum-eval                # CSV evaluation loader, Recall@K/MRR/nDCG/ANN Recall, CSV/JSON export
    ├── ferrum-cli                 # CLI & offline synthetic benchmark binary (`ferrum`)
    └── ferrum-desktop             # Native GUI (`ferrum-desktop`) with Figtree font & 5 views
```

### Acyclic Dependency Rules

- `ferrum-types` has zero internal dependencies.
- `ferrum-ingest`, `ferrum-index`, and `ferrum-openai` depend only on `ferrum-types`.
- `ferrum-store` depends on `ferrum-types` and `ferrum-index` (for snapshot construction).
- `ferrum-rag` orchestrates `types`, `ingest`, `store`, `index`, and `openai`.
- `ferrum-eval` uses `types`, `index`, `ingest`, `openai`, and `store` (never `ferrum-desktop`).
- `ferrum-desktop` and `ferrum-cli` depend on `ferrum-rag` and `ferrum-eval`, never on each other.

---

## Runtime & Concurrency Architecture

```text
ferrum-desktop (egui/eframe UI thread — never blocks)
   │  AppCommand (mpsc, cap=64)          ▲  AppEvent (unbounded mpsc + ctx.request_repaint)
   ▼                                     │
CoordinatorHandle / Tokio Runtime (crates/ferrum-rag/src/worker.rs)
   ├── Ingestion Tasks ──▶ spawn_blocking(lopdf/NFC/chunk) ──▶ Semaphore(N) OpenAI /embeddings
   │                                                                   │
   ├── Retrieval Tasks ──▶ Semaphore(N) query embed ──▶ Arc<IndexSnapshot> (RwLock swap)
   │                                                                   │
   ├── Generation Task ──▶ prompt + untrusted evidence ──▶ OpenAI /responses ──▶ validate_citations
   │                                                                   │
   └── SQLite Worker ────▶ spawn_blocking(Mutex<Store>) ◀──────────────┘
                              └── WAL mode, foreign keys ON, atomic generation activation
```

1. **No DB locks across `.await`:** SQLite operations always run inside short `tokio::task::spawn_blocking` closures; network requests release the `Mutex<Store>` before awaiting OpenAI.
2. **Immutable Index Snapshots:** Search reads an `Arc<IndexSnapshot>` cloned under a brief read lock. Committing or deleting a document builds a fresh snapshot and atomically swaps the `Arc`.
3. **Cancellation:** Every `ImportFiles`, `Ask`, `SearchOnly`, and `TestConnection` command registers a `CancellationToken` keyed by `RequestId`. Clicking **Stop** or **Cancel** aborts inflight HTTP requests/futures cleanly.

---

## Desktop Frontend (`crates/ferrum-desktop`)

### Typography & Theme System ([`theme.rs`](crates/ferrum-desktop/src/theme.rs))

- **Font Family:** Bundles static **Figtree** weights (`Figtree-Regular.ttf`, `Figtree-Medium.ttf`, `Figtree-SemiBold.ttf`, `Figtree-Bold.ttf`) via `include_bytes!` into `egui::FontDefinitions` (`Proportional` uses Figtree Regular; custom named families drive medium/semibold/bold hierarchy; `Monospace` renders metrics and hashes).
- **Color Palettes (switchable in UI & Settings):**
  - **Obsidian Dark (default):** Canvas `#0D1017`, Sidebar `#12161F`, Surface `#171D29`, Elevated `#1E2636`, Borders `#293244`, Accent Indigo `#6972FF`, Copper Citation Accent `#E88A5C`, Semantic Emerald `#22C594`, Amber `#F5B240`, Rose `#F4606C`, Sky `#4CB9F0`.
  - **Warm Stone Light:** Canvas `#F5F7FA`, Sidebar `#EBEFF6`, Surface `#FFFFFF`, Borders `#D8DEE9`, Cobalt Accent `#4F46E5`, Copper `#C65C30`.
- **Accessibility:** Zoom factor (`0.85x`–`1.35x`) and explicit text badges alongside status colors.

### Shell Layout ([`app.rs`](crates/ferrum-desktop/src/app.rs))

- **Left Navigation Rail (`226px`):** Custom geometric Ferrum mark, Collection selector, 5 route buttons, and bottom Active Jobs panel with per-file progress bar + `Cancel`.
- **Top Center Header:** Active route title & subtitle, `Hide/Show Inspector` toggle, `Dark/Light Theme` toggle, and live `Working...` indicator.
- **Collapsible Right Source Inspector (`320px`, resizable):** Displays selected `[S#]` citation or Retrieval Lab hit: `[S#]` + search method badges, document title, 1-based page (or TXT line range), version & effective dates, `score` + `Dense #` + `BM25 #`, selectable `Matched Passage`, `Following Context` (neighboring ordinal chunk), and `Open Original File`.
- **Bottom Status Bar (`30px`):** OpenAI credential status dot, live VectorDB summary (`chunks`, `dims`, `HNSW nodes`, `BM25 docs`, `corpus revision`), active job count, and SQLite DB path.
- **Drag & Drop:** Dropping `.pdf`, `.txt`, or `.md` files anywhere on the window immediately enqueues ingestion into the active collection and switches to `Documents`.

### Application Routes (`enum Route` in [`state.rs`](crates/ferrum-desktop/src/state.rs))

| Route | Module | Capabilities |
|---|---|---|
| **Chat** | [`views/chat.rs`](crates/ferrum-desktop/src/views/chat.rs) | Conversation picker + `+ New Chat`, search mode pills (`Exact KNN`, `HNSW ANN`, `BM25 Sparse`, `Hybrid RRF`) + `MMR` toggle, user/assistant bubbles, answer verification pills (`Grounded`, `Insufficient Evidence`, `Unverified Citations`, `Cancelled`, `Failed`), clickable copper `[S#]` source chips, latency breakdown, `Copy` & `Retry`, Enter-to-send composer with `Stop` cancellation. |
| **Documents** | [`views/documents.rs`](crates/ferrum-desktop/src/views/documents.rs) | Native `rfd` file picker (`+ Import PDF / TXT`), filename/hash/version filter, `+ Collection` creator, `Rebuild Index`, document status/version pills, inline Metadata Editor (`status`: `current`/`archive`/`draft`/`unknown`, `version`, `authority`, `effective_from`, `effective_to`), and two-step confirmed `Delete`. |
| **Retrieval Lab** | [`views/lab.rs`](crates/ferrum-desktop/src/views/lab.rs) | Search-only playground (no LLM cost), live tuning sliders (`top_k`, `dense_candidates`, `sparse_candidates`, `efSearch`, `BM25 k1/b`, `RRF c`, `MMR lambda`), `Build HNSW Graph`, latency breakdown bar (`Local`, `Embed`, `dense`, `sparse`, `fusion`, `mmr`), BM25 fallback indicator, and ranked hit cards linked to Source Inspector. |
| **Evaluation** | [`views/evaluation.rs`](crates/ferrum-desktop/src/views/evaluation.rs) | Load held-out CSV (`rfd`), enforce outside-corpus validation, run retrieval evaluation across any search method, view metric cards (`Recall@K`, `MRR`, `nDCG@K`, `Precision@K`, `p95 Local`, `ANN Recall`, `Abstention`), inspect per-case pass/miss rows, and export CSV/JSON. |
| **Settings** | [`views/settings.rs`](crates/ferrum-desktop/src/views/settings.rs) | Masked API key status, session key override/clear, `Test Connection`, editable Base URL / embedding & generation models / chunk limits / file & page limits, feature toggles (`Embedding Cache`, `Build HNSW Graph`, `Stream Responses (SSE)`), theme & zoom controls, `Rebuild VectorDB`, and `Clear Chat History`. Settings persist to SQLite (excluding API keys). |

---

## Ingestion & Document Lifecycle (`crates/ferrum-ingest`, `crates/ferrum-rag/src/ingestion.rs`)

### Pipeline Stages
`Queued -> Validating -> Parsing -> Chunking -> Embedding -> Staging -> Committing -> Ready | ReadyWithWarnings | NeedsOcr | Failed | Cancelled`

1. **Validation & Hashing:** Canonicalizes path, verifies regular file and `MAX_FILE_SIZE_MB` (default `50 MB`), verifies `%PDF-` magic header or `.txt`/`.md` UTF-8, and computes raw-bytes **SHA-256**.
2. **Deduplication:** Checks `(collection_id, sha256, config_hash)` against active `ready`/`ready_with_warnings` generations so re-importing identical bytes skips duplicate chunks and paid embedding calls.
3. **Managed Originals:** Copies raw bytes atomically (`.part` write + rename) into `DOCUMENTS_PATH/<sha12>_<ext>` — display names are never used as filesystem paths.
4. **Parsing & Normalization:**
   - **PDF (`lopdf`):** Extracts text per 1-based page up to `MAX_PDF_PAGES` (`500`). Pages with empty text and embedded XObject images are flagged `ImageOnly` (`ReadyWithWarnings`); zero extractable pages across the whole PDF yields `NeedsOcr`.
   - **TXT/MD:** Validates UTF-8 and tracks 1-based line ranges (`line_start..line_end`).
   - **Unicode NFC:** Normalizes text to NFC, converts CRLF/CR to LF, strips NUL and disallowed control chars while keeping `\n`, `\t`, accents, math symbols, and identifiers.
5. **Token-Estimated Page-Local Chunking:** Default `target = 512`, `overlap = 64`, `max = 768` estimated tokens (`max(chars/4, words*4/3)`). Prefers sentence/paragraph boundaries in the final 25% of the window, never splits UTF-8 codepoints mid-character, and guarantees forward progress.
6. **Embedding Cache & Atomic Commit:** Looks up `(text_hash, spec_id)` in SQLite first; batches missing chunks (`EMBEDDING_BATCH_SIZE = 32`) behind `Semaphore(MAX_CONCURRENT_REQUESTS)`. Writes `pages`, `chunks`, and `embeddings` under staged generation, then atomically verifies exact counts, sets `documents.active_generation_id`, and increments `collections.corpus_revision`.

---

## SQLite Persistence (`crates/ferrum-store`)

Migration [`0001_initial.sql`](crates/ferrum-store/migrations/0001_initial.sql) enables `PRAGMA foreign_keys = ON`, `journal_mode = WAL`, and `busy_timeout = 5000`, creating 15 tables:

- **Corpus & Vectors:** `collections`, `documents`, `embedding_specs`, `generations`, `pages`, `chunks`, `embeddings` (`CHECK (length(vector_blob) = dims * 4)`), `jobs`
- **Chat & Traces:** `conversations`, `messages`, `retrieval_runs`, `retrieval_hits`
- **Eval & Config:** `eval_runs`, `eval_cases`, `settings`

### Key Storage Invariants
- **Startup Recovery:** On `Store::open()`, any non-terminal `jobs` or `generations` from a crashed run are marked `failed` (`INTERRUPTED`) so partial batches never become searchable.
- **Vector BLOB Codec ([`vectors.rs`](crates/ferrum-store/src/vectors.rs)):** Encodes/decodes little-endian IEEE 754 `f32` bytes without `unsafe` casts, rejecting wrong byte lengths, `NaN`, `Inf`, and zero-norm vectors.
- **Deletion:** Soft-deletes document, clears `active_generation_id`, bumps `corpus_revision`, and refreshes the `IndexSnapshot` immediately so deleted chunks cannot be cited.

---

## VectorDB & Retrieval Algorithms (`crates/ferrum-index`)

### 1. Dense Math & Exact KNN ([`dense/`](crates/ferrum-index/src/dense))
- Vectors are L2-normalized (`||v|| = 1`) on ingestion and index load (`normalize_l2`), rejecting non-finite or zero-norm vectors.
- `cosine(a, b)` accumulates in `f64` and clamps to `[-1.0, 1.0]`.
- `DenseFlatIndex::exact_top_k` stores contiguous row-major `Vec<f32>` and scans eligible chunks with a bounded min-heap (`O(N*d + N*log k)`), breaking ties deterministically by ascending `ChunkId` via `f32::total_cmp`.

### 2. HNSW Approximate Nearest Neighbor ([`hnsw/`](crates/ferrum-index/src/hnsw))
- Defaults: `M = 16`, `M0 = 32`, `efConstruction = 200`, `efSearch = 64`, deterministic SplitMix64 seed `42`.
- Level sampling: `floor(-ln(U) / ln(M))` capped at level 16.
- `SEARCH_LAYER` uses a zero-allocation epoch `visited` array and distance `1 - cosine`.
- `INSERT` descends greedily (`ef = 1`) through upper layers, selects neighbors with the diversity pruning heuristic, and caps bidirectional degrees.
- Narrow collection filters (`eligible.len() * 4 < active_count`) automatically fall back to exact scan over the eligible subset.
- **Disk Persistence (`FRMHNSW1`):** Saved atomically to `VECTOR_INDEX_PATH/hnsw.bin` with SHA-256 checksum, `corpus_revision`, `EmbeddingSpec`, and degree/node bounds validation; stale or corrupt snapshots trigger an automatic rebuild from SQLite.

### 3. Sparse BM25 ([`sparse/`](crates/ferrum-index/src/sparse))
- **Analyzer (`analyze_terms`):** Casefolds text while keeping compound identifiers intact (`ERR-422-PDF`, `/v1/query`, `snake_case`) alongside decomposed alphanumeric sub-tokens.
- **Scoring:** Non-negative IDF `ln(1 + (N - df + 0.5) / (df + 0.5))` with `k1 = 1.2`, `b = 0.75`.

### 4. Hybrid RRF & MMR ([`fusion.rs`](crates/ferrum-index/src/fusion.rs), [`mmr.rs`](crates/ferrum-index/src/mmr.rs))
- **RRF:** Deduplicates dense and sparse candidate lists (default depth `20` each) and fuses via $\sum_j \frac{w_j}{c + \text{rank}_j(d)}$ (`c = 60`, `w = 1.0`), preserving `dense_rank` and `sparse_rank`. If embedding fails offline during `Hybrid`, falls back explicitly to BM25 and marks `used_bm25_fallback = true`.
- **MMR:** Reranks candidates in $O(k \cdot C \cdot d)$ using a maintained per-candidate max-similarity cache (`lambda = 0.75`).

---

## Grounded Generation, Citations & OpenAI Integration (`crates/ferrum-openai`, `crates/ferrum-rag`)

- **Prompt Injection Framing ([`prompt.rs`](crates/ferrum-rag/src/prompt.rs)):** Developer instructions sit in the `instructions` field; the user question, up to 4 recent turns, and `S1..Sn` evidence objects are JSON-serialized in `input` with explicit untrusted-data framing and zero tools enabled.
- **Citation Validator ([`citations.rs`](crates/ferrum-rag/src/citations.rs)):** Parses `[S#]` brackets from the generated response and verifies every referenced ID exists in the active `SourceCitation` slice:
  - `Grounded`: At least one valid `[S#]` and zero invalid IDs.
  - `InsufficientEvidence`: Model abstained cleanly without invalid IDs (or 0 hits found before generation).
  - `Unverified`: Invented `[S#]` IDs or zero citations on a substantive answer.
- **OpenAI Client ([`crates/ferrum-openai`](crates/ferrum-openai)):**
  - `POST /v1/embeddings` (`encoding_format: "float"`): validates exact response count, index bounds/uniqueness (reordering by returned `index`), dimension, finiteness, and non-zero norm.
  - `POST /v1/responses` (`store: false`): supports non-streaming and CRLF/LF SSE streaming (`SseFramer` checking `response.output_text.delta`, `response.completed`, `response.failed`/`error`, and incomplete EOF).
  - Retries `429` (respecting `Retry-After`) and `408`/`5xx` with bounded exponential backoff; never retries `400`/`401`/`403`; redacts `ApiKey` in all `Debug`/`Display` output.

---

## Evaluation & CLI (`crates/ferrum-eval`, `crates/ferrum-cli`)

### Metrics ([`metrics.rs`](crates/ferrum-eval/src/metrics.rs))
- `Recall@K`, `Precision@K`, `MRR`, `nDCG@K`
- `ANN Recall@K` (HNSW top-k overlap vs exact KNN oracle)
- `Abstention Accuracy` (for `is_negative = true` rows)
- Nearest-rank `p50` / `p95` local retrieval latency (`ms`)

### CLI Commands (`ferrum`)
```bash
cargo run -p ferrum-cli -- init --workspace ./data
cargo run -p ferrum-cli -- ingest --workspace ./data --collection demo ./path/to/doc.pdf
cargo run -p ferrum-cli -- list --workspace ./data --collection demo
cargo run -p ferrum-cli -- search --workspace ./data --collection demo --method hybrid --top-k 6 "ERR-422-PDF"
cargo run -p ferrum-cli -- ask --workspace ./data --collection demo "What is the annual leave policy?"
cargo run -p ferrum-cli -- rebuild --workspace ./data --method hnsw
cargo run -p ferrum-cli -- evaluate --workspace ./data --collection demo --dataset ./answer_key.csv --json
cargo run -p ferrum-cli -- benchmark --count 1000 --dimension 1536 --seed 42
```

---

## Configuration (`.env`)

Copy `.env.example` to `.env` and set `OPENAI_API_KEY` and `OPENAI_GENERATION_MODEL` (accessible to your OpenAI account). Key defaults:

| Variable | Default | Notes |
|---|---|---|
| `OPENAI_BASE_URL` | `https://api.openai.com/v1` | OpenAI API root |
| `OPENAI_EMBEDDING_MODEL` | `text-embedding-3-small` | `OPENAI_EMBEDDING_DIMENSIONS=1536` |
| `OPENAI_GENERATION_MODEL` | *(required for Ask)* | Configured per account |
| `DATABASE_PATH` | `./data/ferrum.db` | Embedded SQLite WAL database |
| `DOCUMENTS_PATH` | `./data/documents` | Managed copy of imported files |
| `VECTOR_INDEX_PATH` | `./data/indexes` | Persisted `hnsw.bin` snapshot |
| `CHUNK_SIZE` / `CHUNK_OVERLAP` / `MAX_CHUNK_SIZE` | `512` / `64` / `768` | Estimated token window bounds |
| `RETRIEVAL_METHOD` / `TOP_K` | `exact` / `6` | `exact`, `hnsw`, `bm25`, `hybrid` |

---

## Download & Run as a macOS Application

### Option A: Download from GitHub Releases
1. Push a release tag (e.g. `git tag v0.1.0 && git push origin v0.1.0`) or run the **Release macOS App** GitHub Actions workflow (`.github/workflows/release-macos.yml`).
2. Download `Ferrum-macOS-arm64.dmg` (Apple Silicon) or `Ferrum-macOS-x86_64.dmg` (Intel) — or the `.zip` archive — from GitHub Releases.
3. Open the `.dmg` and drag **Ferrum.app** into `/Applications`.
4. **First launch (unsigned/ad-hoc build):** Right-click `Ferrum.app` in Finder and choose **Open** -> **Open** (standard macOS prompt for unsigned apps downloaded from the internet).
5. Open **Settings** inside Ferrum to enter your OpenAI API key (saved to macOS Keychain under `com.ferrum.openai`). When launched as a `.app` bundle, Ferrum automatically stores its SQLite database, imported documents, and HNSW snapshots in `~/Library/Application Support/Ferrum/`.

### Option B: Build `Ferrum.app`, `.dmg`, and `.zip` Locally from Git
```bash
git clone <your-repo-url> ferrum
cd ferrum
chmod +x scripts/package_macos.sh
./scripts/package_macos.sh
open dist/Ferrum.app
```
Outputs in `dist/` (ignored by git): `Ferrum.app`, `Ferrum-macOS-<arch>.dmg`, and `Ferrum-macOS-<arch>.zip`.

---

## Build, Run & Verification

```bash
# Run desktop application (loads .env automatically)
cargo run --release

# Lint & test offline (zero paid API calls required)
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
```

### Current Verification Scope & Limitations
- All unit and integration tests run offline using `MockProvider`, deterministic seeded vectors, and temporary/in-memory SQLite databases.
- **No OCR engine bundled:** Image-only PDF pages are flagged with warnings (`ReadyWithWarnings` / `NeedsOcr`) rather than fabricated text.
- **Token estimation:** Chunking and context budgeting use a fast character/word heuristic rather than a model-exact BPE tokenizer crate.
- **Local-first storage:** Workspace files and SQLite are readable by the local OS user; rely on OS disk encryption if at-rest encryption is required.
