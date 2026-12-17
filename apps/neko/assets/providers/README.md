# The providers' marks

Three marks, one per runtime Neko runs, drawn wherever Neko names the agent that does the work (`apps/neko/src/provider_mark.rs`;
docs/knowledge/design.md, "Provider marks").

| File | Runtime | From | Licence | Changed |
| --- | --- | --- | --- | --- |
| `claude.svg` | `claude` | T3 Code, `apps/web/src/components/Icons.tsx` (`ClaudeAI`), commit 3f787bc | MIT, Copyright (c) 2026 T3 Tools Inc. | the path set on a square 257 view box, filled in Claude's orange `#d97757` as T3 fills it |
| `openai.svg` | `codex` | T3 Code, the same file (`OpenAI`) | MIT, Copyright (c) 2026 T3 Tools Inc. | its `100 100 411 411` view box moved to `0 0 411 411`; filled with `currentColor`, so Neko draws it in the ink (black in light, white in dark), as T3 does |
| `gemini.svg` | `gemini` | Lobe Icons, `@lobehub/icons-static-svg` 1.107.0, `gemini-color.svg` (T3 Code has no Gemini mark of its own; its other marks come from the same set) | MIT, Copyright (c) 2023 LobeHub | its title and its 1em size removed |

The licence texts are in `THIRD_PARTY_LICENSES/` (`t3code-LICENSE.txt`, `lobe-icons-LICENSE.txt`) and the credits in `NOTICE`.

**They are trademarks.** Claude is Anthropic's, the OpenAI mark is OpenAI's, Gemini is Google's. The MIT licences above cover the
drawings as files, not the marks. Neko uses each only to say which provider does a piece of work, never as its own branding, and
is not affiliated with or endorsed by any of them.

Each file is a whole SVG on a square view box from 0, which Rune draws as an icon: `include_str!` reads it in at build time, so the
app bundle needs no copy of the folder. Rune draws a file that names its own colours (Claude's, Gemini's) in them, and one in
`currentColor` (OpenAI's) in the ink it is given. Keep the files free of `>` inside comments and attributes (Rune reads an icon
element by element).
