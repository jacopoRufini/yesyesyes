# Changelog

## Unreleased

- The window starts with a **Configuration** section; the Claude Code channel is now **HTTP**, its
  options reordered and renamed, with **Follow Claude's opinion** suggested.
- Notifications start with the rule Claude / **Allow once**.
- Regex and wildcards match a Bash command with or without `Bash: ` in front.
- The local LLM supports Ollama only (llama.cpp removed), and loads the model only when you press
  **Load**.
- **Recent requests** is now **Prompt History**; its default file is `history.jsonl` (an old
  `clicks.jsonl` is renamed).
- Updates: once a day the release builds look for a newer release and the tray menu offers to
  install it (**Check for updates once a day** in the window turns it off).
- `install.sh` installs the latest release on macOS and Linux with one `curl` command.
- The release workflow can sign the macOS app with a fixed certificate, so the Accessibility
  permission survives updates.
- `scripts/llm_eval.py` reads `history.jsonl` and finds it on Linux and Windows too.

## 1.0.0

First release: tray app for macOS, Windows and Linux that answers Claude's permission requests.

- Claude Code requests through a local HTTP hook: ignore, allow or deny everything, regex,
  wildcard, local LLM (Ollama or llama.cpp) and Claude's own opinion.
- Notifications: presses chosen buttons (for example Claude Desktop's **Allow once**) for the apps
  and labels you list.
- Recent requests with the chat name, the option that answered and an optional log file.
- **Turn off after** inactivity, so it is not left answering by mistake.
