# eel

ER and other diagrams from the schema, migrations or diagram text you already have, drawn without a browser or a database. For developers who want them rebuilt from source in CI, docs or a pull request. Not affiliated with the [Mermaid](https://mermaid.js.org) project.

![shop schema, paper theme](https://raw.githubusercontent.com/keonik/eel/main/docs/images/shop-paper.png)

```sh
npm i -g @keonik/eel     # or run it once with: npx -y @keonik/eel

eel prisma/migrations -o erd.svg     # SQL migrations, no database
eel schema.sql -o erd.svg            # also .dbml, .graphql, .dot, graph .json
eel diagram.mmd -o diagram.png       # any Mermaid 13 diagram type
```

Every input, output, option and limit is in the [repository README](https://github.com/keonik/eel#readme), including [Using eel from an AI agent](https://github.com/keonik/eel#using-eel-from-an-ai-agent).
