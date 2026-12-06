## What this changes

## How it was tested

## Checklist

- [ ] Desktop app and command line match: the feature or setting is on
      both sides, with a row in `docs/feature-parity.md` (see
      CONTRIBUTING.md).
- [ ] Changes the number or type of files written? "What gets saved" in
      Settings, `--dry-run` and the screenshot note still say exactly what
      is written.
- [ ] Adds a control that only applies in some cases? It is hidden, or
      says why it doesn't apply, in the other cases. No control that does
      nothing.
- [ ] Can it fail or write a bad file? There is a check, and a message
      that says what happened and what to do next; never a plain success.
- [ ] Changes where a format shows in HDR? `HdrFormat::shows_hdr_in` and
      the table in `docs/desktop-app.md` are updated.
- [ ] Named with the words users search for, as in the format choices
      ("JPEG XL", "JPEG XR"), with file extensions only for file names.
- [ ] Anything that changes the files made or what a viewer shows is in
      visible text, not only in a tooltip.
- [ ] A setting's explanation is behind an (i) after it
      (`theme::explained`), never a tooltip on the control itself; plain
      tooltips are for buttons and links.
- [ ] CHANGELOG.md has an entry under [Unreleased].
