# OpenScreenTime — the console

The parents' web console and the kid's page, served by the server from
`OST_WEB_DIR`. React 18 · Vite · Tailwind · TypeScript (strict) · Bun.
The look is the brand board's (`../brand/board.html`): tokens in
`src/theme.css`, icons only from `../brand/icons`.

```bash
bun install
bun run dev     # http://localhost:5173, proxies /api and /agent to :8080
bun run check   # tsc + bun test
bun run build   # → dist/
```

There is no mock mode: run the server (`cd ../server && cargo run`) and point
the dev server at it. `docs/API.md` is the contract; `src/types.ts` mirrors it
(and `Rules` mirrors `rules/src/lib.rs`).

## Pages (`src/pages/`, path routes)

| Path | Who | What |
|---|---|---|
| `/login` | anyone | passkey sign-in, first run (`/#setup=…`), "Lost your passkey?" |
| `/` | parent | the family: rings, asks, Pause everything, add a person |
| `/child/:id`, `/child/:id/rules` | parent | a person's today, and their `Rules` |
| `/computers` | parent | computers, who's who, unlock codes, adding one |
| `/settings` | parent | passkeys, recovery codes, invite a parent, sign out |
| `/pair/:code` | parent | claim a computer that ran `sudo ost pair` |
| `/approve/:id` | parent | yes / no to an ask (made for a phone) |
| `/invite/:token` | invited parent | make a passkey and join |
| `/kid#t=…` | kid token | the kid's own page: ring, time left, ask for more |

`lib/schedule.ts` is held to `../rules/tests/vectors.json`, the same vectors
the rules crate tests.
