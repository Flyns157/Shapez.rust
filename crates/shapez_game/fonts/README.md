# Polices des noms de langue

Sous-ensembles des polices Noto (SIL Open Font License, voir `LICENSE-*.txt`) qui ne
contiennent que les caractères des noms de langue du dialogue de langue (`简体中文`,
`日本語`, `Русский`, `עברית`…). Ils sont embarqués dans le binaire
(`src/screens/main_menu/dialogs.rs`) pour que ces noms s'affichent même sans
`cargo xtask import-assets --fonts`.

Régénérer après un changement de `LANGUAGES` (`src/i18n.rs`), polices complètes
téléchargées et `pip install fonttools` :

```sh
pyftsubset ../../../assets/fonts-noto/NotoSansSC-Regular.otf --text='简体中文' \
  --output-file=NotoSansSC-Regular-names.otf --no-hinting --layout-features='*'
```

Une commande par police : `--text` réunit les noms des langues qui l'utilisent
(`NotoSans-Regular.ttf` : `РусскийУкраїнська`).
