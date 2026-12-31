# Dossier de conception de mdi

mdi est un éditeur Markdown de bureau, en Rust. Ces documents décrivent ses
besoins, son interface, son architecture et son déroulement.

| Document | Contenu |
|---|---|
| [1. Besoins](01-besoins.md) | Contexte, acteurs, exigences, cas d'utilisation |
| [2. Interface](02-interface.md) | Zoning, wireframes, enchaînement des écrans, charte, accessibilité |
| [3. Architecture](03-architecture.md) | Contexte, couches, sécurité, déploiement, éco-conception |
| [4. Classes](04-classes.md) | Édition, modèle Markdown, panneaux |
| [5. Comportement](05-comportement.md) | Séquences, états, activité |
| [6. Données](06-donnees.md) | Fichiers enregistrés et leur modèle |
| [7. Planning](07-planning.md) | Gantt, prévu et réalisé, suivi qualité |
| [8. Tests](08-tests.md) | Stratégie, plan de tests, cas détaillé |

- **Écrits après coup**, le 31/12/2026, à partir du code, de l'historique git
  et de `docs/`. La conception a avancé en même temps que le code, avec une
  feuille de route écrite le premier jour.
- **Développement et documents assistés par IA** (Claude Code).
- **Simplifiés :** les diagrammes de classes gardent les champs utiles à la
  compréhension. Rust n'a pas d'héritage : une « classe » est une `struct` ou
  un `enum`, une « interface » un `trait`.

Les diagrammes sont en [Mermaid](https://mermaid.js.org) : GitHub les affiche ;
mdi montre leur code.
