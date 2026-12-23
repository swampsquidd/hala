# Userscripts

1. Put your `.js` files in this folder.
2. Set `"useUserscripts": true` in `config/hala.config.json`.
3. Restart HalaBrowser.

The folder is passed to the engine with `--userscripts`. Nothing is passed while there is no `.js` file here.

A userscript can read and change the pages you open, including pages where you are signed in. Only add scripts you have read and trust. Extension APIs such as `GM_*` are not provided.
