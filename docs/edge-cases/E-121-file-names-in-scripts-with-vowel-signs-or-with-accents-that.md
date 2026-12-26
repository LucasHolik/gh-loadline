---
id: E-121
title: File names in scripts with vowel signs, or with accents that macOS and Git may write in two ways
status: handled
paths:
  - src/new.rs
---

Signs of Indic and South-East Asian scripts stay, and accents typed as a character of their own are dropped from the name but not the title. Handled: tested in `src/new.rs`. A few letters, such as vowels typed in two parts in Bengali, may still change on macOS. Not handled, low priority.
