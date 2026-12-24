# AdaptiveMind — Technical Research Summary (`RESEARCH.md`)

> **Disclaimer**: AdaptiveMind is an independent open-source project. It is **not** an official implementation of NeoCognition or ApprenticeBench. Research concepts cited below are attributed to their original authors and publications.

This document distinguishes between:
- **Confirmed capabilities / published findings** (grounded in primary papers or official documentation)
- **Research hypotheses** (plausible ideas requiring controlled empirical validation)
- **AdaptiveMind architectural proposals** (our concrete engineering choices)

---

## 1. Core Thesis: Continual Learning as World Modeling

**Primary conceptual source**: NeoCognition, *"Continual Learning is World Modeling"* (`https://neocognition.io/blog/continual-learning-is-world-modeling`).

### Confirmed conceptual points
- When humans onboard into a specific professional environment (e.g., an unfamiliar repository or accounts-payable desk), they do not retrain their general intelligence; they build a **functional mental model** of that environment: objects, unwritten conventions, workflows, failure modes, and causal effects of actions.
- Digital working environments are predominantly **symbolic** (files, AST symbols, configs, CLI commands, exit codes, HTTP statuses, DB schemas, tests).
- Static fine-tuning requires static expert demonstrations and risks catastrophic forgetting; online RL requires resettable sandboxes rarely available in live user workspaces; naive append-only Markdown notes grow monotonically without structure, validity checks, or bounded retrieval.

### Related benchmark: ApprenticeBench
- Developed by NeoCognition (`apprenticebench.com`), ApprenticeBench evaluates long-horizon computer-use agents over simulated extended workflows (e.g., accounts payable in Odoo), testing adaptation from handbooks, historical records, evolving policies, and feedback.
- **Hypothesis for AdaptiveMind**: Software engineering agents experience the same micro-world learning problem—repeatedly re-discovering build commands, project layouts, failing flags, and repository invariants across sessions. A lightweight symbolic world model plus typed, validated memory should reduce repeated exploration and repeated errors without updating LLM weights.

---

## 2. Foundational Agent Memory & Self-Improvement Papers

| Work | Authors / Venue | Core Mechanism | What AdaptiveMind Borrows | What We Intentionally Avoid |
| :--- | :--- | :--- | :--- | :--- |
| **Voyager** (`arXiv:2305.16291`) | Wang et al. (2023) | Open-ended lifelong learner with an ever-growing, self-verified executable skill library and iterative prompting | Verified skill library with explicit preconditions and verification checks | Unrestricted auto-execution of LLM-generated arbitrary code without approval/sandbox |
| **Reflexion** (`arXiv:2303.11366`) | Shinn et al. (2023) | Verbal reinforcement learning: agents reflect on failures and store reflections in an episodic buffer | Explicit **Negative Memory** capturing failed approaches and exact failure conditions | Treating unverified verbal self-critique as ground truth |
| **ExpeL** (`arXiv:2308.10144`) | Zhao et al. (2023) | Autonomous experience gathering across tasks, distilling generalized natural-language insights recalled at inference | Experience distillation separating raw observations from generalized candidate insights | Heavy mandatory LLM calls for every ingestion event |
| **Generative Agents** (`arXiv:2304.03442`) | Park et al. (2023) | Memory stream + periodic reflection synthesis + recency/importance/relevance retrieval scoring | Multi-factor retrieval ranking (relevance × recency × importance/confidence) and periodic consolidation | Unbounded prose streams with no invalidation or hash verification |
| **A-MEM** (`arXiv:2502.12110`) | Xu et al. (2025) | Zettelkasten-inspired dynamic memory notes with associative cross-links that evolve as new memories arrive | Associative linking between related memories and world-model entities; evolving notes with provenance | Relying solely on LLM-generated links without symbolic entity grounding |

---

## 3. Memory Taxonomy

Cognitive science and modern agent-memory systems commonly separate memory by temporal horizon and functional role:

1. **Episodic Memory**: Time-stamped task traces, actions taken, tool outputs, exit codes, and outcomes.
2. **Semantic Memory**: Confirmed, context-independent facts and repository invariants (e.g., "Workspace uses `rusqlite` with `bundled` + `fts5`").
3. **Procedural Memory**: Tested multi-step workflows and skills (how to build, verify, migrate, release).
4. **Working Memory**: Strictly bounded active context for the current task/session.
5. **Negative Memory** *(AdaptiveMind proposal)*: Verified failure modes paired with conditions (`command X fails on Windows PowerShell 5.1 when using &&`).
6. **Environmental Memory**: Machine, OS, shell, installed toolchains, and project metadata.

---

## 4. Symbolic World Models, Knowledge Graphs & Agentic RAG

- **Confirmed**: Relational/graph representations allow exact lookup and multi-hop traversal over entities (files, modules, symbols, dependencies, commands) that pure vector embeddings often blur or hallucinate.
- **Confirmed**: SQLite FTS5 (BM25) provides fast, deterministic, zero-daemon lexical retrieval over exact identifiers, error strings, flags, and file paths—where dense embeddings frequently underperform.
- **AdaptiveMind proposal**: Combine a typed relational symbolic graph (`world_entities`, `world_relations`, `world_transitions`) with SQLite FTS5 lexical search and lightweight vector similarity (cosine over local hash n-gram embeddings by default, optional `fastembed`/ONNX behind a feature flag).

---

## 5. Memory Consolidation, Distillation & Anti-Poisoning

- **Confirmed risks**:
  - **Memory poisoning / epistemic drift**: Saving agent hypotheses or transient errors as verified facts causes cascading errors across future sessions.
  - **Prompt injection via stored memory**: Untrusted repository files, tool outputs, or web content persisted into memory can hijack future agent turns if interpolated directly as system instructions.
  - **Stale knowledge**: Codebases change; facts true at commit `A` silently rot by commit `B`.
- **AdaptiveMind architectural proposals**:
  - Strict epistemic status ladder: `observation` → `hypothesis` → `verified` | `refuted` | `stale` | `archived`.
  - Objective evidence checks (file existence, BLAKE3 content hash, git revision, exit codes) preferred over LLM self-confidence.
  - Full `knowledge_versions` snapshots and `audit_log` enabling rollback of bad updates.
  - Mandatory `<untrusted_memory_data>` boundary framing and injection-pattern tagging on all retrieved context.
  - Deterministic, zero-LLM continual learning mode as the baseline so the system works offline, fast, and at zero extra token cost.
