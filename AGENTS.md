# Thread

- `backend/` is the standalone Blood service. Read [backend/AGENTS.md](backend/AGENTS.md) before working on it.
- `desktop/` is the standalone Rust/Rune client. Read [desktop/AGENTS.md](desktop/AGENTS.md) before working on it. It can run and be tested without the backend.
- Keep project skills in [`.agents/skills/`](.agents/skills/), with no agent-specific copies.

## Rules for agents

- Do not run Git commands. If a commit would help, suggest a commit message using [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/).
- Use direct language. Avoid em dashes, AI filler, and decorative dot or bullet glyphs. Use plain Markdown lists when helpful.
- Keep comments sparse. Explain non-obvious constraints or decisions, not what the next line already says.
- Do not hardcode credentials or environment-specific settings. Validate required configuration and fail clearly rather than silently substituting fallback values. Document any intentional defaults.
