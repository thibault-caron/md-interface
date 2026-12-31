# 7. Planning et suivi

**Reconstitué** le 31/12/2026 à partir des 295 commits. Les barres vont du
premier au dernier commit d'un sujet, au jour près : ce n'est pas du temps
passé. Aucune date n'avait été prévue au départ, seulement un ordre.

## Diagramme de Gantt

```mermaid
gantt
    title mdi, du 12 au 31 décembre 2026
    dateFormat YYYY-MM-DD
    axisFormat %d/%m
    todayMarker off
    tickInterval 2day
    section Socle
    Fenêtre, onglets, volets, réglages     :s1, 2026-12-12, 1d
    Édition et enregistrement              :s2, 2026-12-12, 2d
    CI Windows                             :s3, 2026-12-13, 1d
    Palette, plan, zoom                    :s4, 2026-12-18, 1d
    section Cœur Markdown
    Aperçu et réanalyse partielle          :m1, 2026-12-13, 1d
    Commandes Markdown et tableaux         :m2, 2026-12-13, 1d
    Couleurs du mode Source                :m3, 2026-12-14, 1d
    Arbre de blocs, optimisation           :m4, 2026-12-18, 2d
    Refonte du stockage                    :m5, 2026-12-25, 1d
    Images, notes, HTML                    :m6, 2026-12-25, 2d
    section Défauts (lint)
    Premières règles                       :l1, 2026-12-16, 2d
    Module séparé, toutes les règles       :l2, 2026-12-25, 2d
    section Édition visuelle
    Mode Live                              :v1, 2026-12-27, 2d
    Un seul mode Visual                    :v2, 2026-12-29, 1d
    Pliage, recherche, menus               :v3, 2026-12-30, 1d
    section Outils
    Recherche dans le dossier              :o1, 2026-12-27, 2d
    Sessions, fenêtres, fichiers en fond   :o2, 2026-12-28, 1d
    Terminal                               :o3, 2026-12-28, 1d
    Git                                    :o4, 2026-12-29, 1d
    Modèles, voix                          :o5, 2026-12-29, 1d
    Fichiers, images web, plan filtré      :o6, 2026-12-31, 1d
    section Contributions à gpui-kit
    Retour à la ligne (4920)               :g1, 2026-12-19, 2d
    Taille de police (5230)                :g2, 2026-12-26, 2d
    section Jalons
    Revue après les commandes              :milestone, 2026-12-13, 0d
    Refonte du cœur décidée                :milestone, 2026-12-19, 0d
    Revue avant l'édition visuelle         :milestone, 2026-12-26, 0d
    Version 0.1.0                          :milestone, 2026-12-30, 0d
```

## Prévu et réalisé

L'ordre prévu est celui de la feuille de route écrite le 12/12
(`git log -- docs/roadmap.md`).

| Prévu | Étape | Première version | Écart et raison |
|---|---|---|---|
| 1 | Fenêtre, volets, onglets | 12/12 | Conforme |
| 2 | Arbre, édition | 12/12 - 13/12 | Conforme |
| 3 | Aperçu Markdown | 13/12 | Conforme |
| 4 | Commandes Markdown | 13/12 | Conforme |
| 5 | Lint | 16/12 | Repris le 25/12 : trop lent, sorti dans son module |
| 6 | Terminal | 28/12 | **Après** l'étape 8 |
| 7 | Git | 29/12 | **Après** l'étape 8 ; programme `git` au lieu de la bibliothèque `gix` |
| 8 | Édition visuelle | 27/12 | **Avancée :** le cœur du produit d'abord |
| non prévu | Performance, contributions à gpui-kit | 18/12 - 27/12 | Interface figée sur les gros fichiers, cause trouvée dans la bibliothèque |
| non prévu | Recherche, modèles, voix | 27/12 - 29/12 | Besoins ajoutés en cours de route |

Aucun commit du 22 au 24 décembre.

## Avancement

```mermaid
xychart-beta
    title "Lignes de Rust (milliers), tests compris"
    x-axis ["12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31"]
    y-axis "Milliers de lignes" 0 --> 70
    bar [1.8, 6.9, 7.6, 7.6, 8.6, 8.6, 10.9, 12.3, 12.3, 12.3, 12.3, 12.3, 12.3, 15.4, 25.3, 34.1, 43.5, 53.7, 58.7, 62.2]
```

| Type de commit | Nombre |
|---|---|
| Fonctionnalités (`feat`) | 117 |
| Corrections (`fix`) | 62 |
| Documentation (`docs`) | 57 |
| Remaniement (`refactor`) | 15 |
| Performance (`perf`) | 14 |
| Autres (`chore`, `test`, `ci`, `style`...) | 30 |

## Méthode et qualité

Démarche itérative, seul : une feuille de route, un état du projet
(`docs/status.md`) avec la prochaine étape, et de petites livraisons.

| Procédure | Règle |
|---|---|
| Revue de code | À chaque jalon ou environ 3 000 lignes : 13 rapports de revue dans `docs/history/` |
| Commits | Un sujet par commit, préfixes *Conventional Commits* |
| Contrôle | `cargo fmt`, `clippy` sans avertissement, tests |
| Intégration continue | Vérification, `clippy` et tests sous Windows à chaque envoi de code |
| Décisions | Écrites avec leur date et leur raison dans `docs/` |

**À améliorer :** estimer les tâches et noter les dates prévues, pour pouvoir
mesurer un retard ; ajouter les tests sous Linux à l'intégration continue.
