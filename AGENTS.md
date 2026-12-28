# Thread

The backend is a standalone Blood package in `backend/`. Read [backend/AGENTS.md](backend/AGENTS.md) before working on it; it links to the pinned Blood skill, language docs, and HTTP guide.

## Rules for agents

- Do not run Git commands. If a commit would help, suggest a commit message using [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/).
- Use direct language. Avoid em dashes, AI filler, and decorative dot or bullet glyphs. Use plain Markdown lists when helpful.
- Keep comments sparse. Explain non-obvious constraints or decisions, not what the next line already says.
- Do not hardcode credentials or environment-specific settings. Validate required configuration and fail clearly rather than silently substituting fallback values. Document any intentional defaults.
