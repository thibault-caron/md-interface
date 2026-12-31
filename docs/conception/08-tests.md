# 8. Plan de tests

## Stratégie

| Niveau | Ce qui est vérifié | Où | Nombre |
|---|---|---|---|
| Unitaire | Analyse, règles, transactions, recherche, réglages | `crates/*` | 530 |
| Interface | L'application réelle dans une fenêtre invisible : touches, clics, fichier relu | `app/src/ui_tests/` et `app/src` | 247 |
| Comparaison | Réanalyse partielle identique à l'analyse complète, sur des milliers de modifications | `crates/markdown` | (compris) |
| Architecture | Les modules réutilisables n'ont que les dépendances permises | `crates/{text,markdown,lint,markdown_view}` | (compris) |
| Manuel | Aspect, dialogues du système, voix | `samples/` | à consigner |

**Environnement :** dossiers temporaires, sans réseau ni réglages de
l'utilisateur. Commande : `cargo test --workspace`. Sous Windows, à chaque envoi
de code par l'intégration continue.

**Dernière exécution :** 31/12/2026, Linux, aucun échec ; 5 tests ignorés
volontairement (mesures ou matériel).

## Plan (extrait à compléter)

| N° | Exigence | Action | Résultat attendu | Automatisé | Obtenu |
|---|---|---|---|---|---|
| T1 | F5 | `Ctrl+S` sur un fichier changé par un autre programme | Question avant d'écraser | Oui | Conforme |
| T2 | F5 | Taper pendant l'enregistrement | Le texte tapé reste « non enregistré » | Oui | Conforme |
| T3 | F7 | Créer un fichier dont le nom existe | Refus, fichier d'origine intact | Oui | Conforme |
| T4 | F7 | Renommer un fichier ouvert et modifié | L'onglet suit, texte et annulation gardés | Oui | Conforme |
| T5 | F7 | Corbeille indisponible | Fichier gardé, avertissement | Oui | Conforme |
| T6 | F7 | Supprimer un dossier et un fichier qu'il contient | Une question, dossier déplacé une fois | Oui | Conforme |
| T7 | F4 | Passer de Visual à Source | Même endroit du document | Oui | Conforme |
| T8 | N8 | Ouvrir l'application sous Windows | Fenêtre, saisie, dialogues corrects | Non | **À faire** |
| T9 | N7 | Parcourir l'application sans souris | Toute action courante possible | En partie | **À faire** |

## Tests de sécurité

| Menace | Test | État |
|---|---|---|
| Écraser le travail d'un autre programme | T1 | Fait |
| HTML hostile dans un document | Les balises non permises s'affichent comme du texte | Fait |
| Ordre envoyé par un autre programme | Demande sans le bon secret refusée | Fait (`a_stranger_is_not_heard`) |
| Dépendance vulnérable | `cargo audit` | **À ajouter** à l'intégration continue |

## Cas détaillé : T4, renommer un fichier ouvert

| | |
|---|---|
| **Test** | `another_name`, dans `app/src/ui_tests/files.rs` |
| **Préparation** | `a.txt` contient `abc`, il est ouvert |
| **Entrées** | Taper `x`, renommer en `b.txt`, taper `y`, `Ctrl+S` |
| **Attendu** | `b.txt` contient `xyabc` ; `a.txt` n'existe plus ; aucun avertissement |
| **Obtenu** | Identique |
| **Écart** | Aucun |
