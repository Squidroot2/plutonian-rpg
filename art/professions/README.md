# Profession illustrations

Each SVG uses the background's stable catalog ID as its filename.
Keep the 10:7 frame and leave the caption to the menu.
To export the runtime images from the repository root with librsvg, run

```sh
for source in art/professions/*.svg; do
    rsvg-convert -w 600 "$source" -o "assets/ui/professions/$(basename "$source" .svg).png"
done
```
