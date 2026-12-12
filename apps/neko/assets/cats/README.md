# The cats' illustrations

Eight pictures, one per face id (`tabby`, `ginger`, `tuxedo`, `calico`, `siamese`, `void`, `snow`, `smoke`), 1024 by 1024.

**They are AI-generated.** The project owner made them with Figma's AI image generator; their embedded content credentials name OpenAI's image model as the generator. They are not original work released under
Neko's MIT licence, and the MIT licence does not cover them. Neko claims only whatever rights the output carries, which may be none.

Each file carries its content credentials (a C2PA manifest in a `caBX` PNG chunk, naming the generator and marking the image as
AI-made). Do not resize, re-encode or strip them: the files are shipped as they are, and the app scales them when it draws them.
`scripts/build-app.sh` copies them into the app's `Resources/cats`.

Which cat is which, and how they are cropped and scaled: `docs/knowledge/design.md`, "Faces".
