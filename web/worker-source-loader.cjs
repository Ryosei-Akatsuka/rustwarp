// Webpack 5 adapter for scratch-vm's webpack 4 extension worker loaders.
// Copyright TurboWarp contributors. GPL-3.0-only.
const {EntryPlugin} = require('webpack');
const WebWorkerTemplatePlugin = require('webpack/lib/webworker/WebWorkerTemplatePlugin');

module.exports.pitch = function (request) {
    this.cacheable(false);
    const callback = this.async();
    const workerFilename = new URLSearchParams(this.query).get('name');
    const name = workerFilename ? 'extension-worker' : 'iframe-extension-worker';
    const filename = workerFilename?.replace('[hash]', '[contenthash]') ?? '[name].[contenthash].js';
    const child = this._compilation.createChildCompiler(name, {filename});
    if (workerFilename) new WebWorkerTemplatePlugin().apply(child);
    new EntryPlugin(this.context, `!!${request}`, {name}).apply(child);
    child.runAsChild((error, entries, compilation) => {
        if (error) return callback(error);
        if (compilation.errors.length) return callback(compilation.errors[0]);
        const [filename] = entries[0].files;
        if (workerFilename) {
            return callback(null, `module.exports = function () {
                return new Worker(__webpack_public_path__ + ${JSON.stringify(filename)});
            };`);
        }
        return callback(null, `module.exports = ${JSON.stringify(compilation.getAsset(filename).source.source())};`);
    });
};
