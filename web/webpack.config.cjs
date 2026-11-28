const path = require('node:path');
const fs = require('node:fs');
const {ProvidePlugin, sources: {RawSource}} = require('webpack');
const HtmlWebpackPlugin = require('html-webpack-plugin');

const addons = path.join(__dirname, 'addons', 'index.js');
const workerLoader = path.join(__dirname, 'worker-source-loader.cjs');
const faviconPath = path.join(__dirname, 'favicon.ico');

class EmitFaviconPlugin {
    apply(compiler) {
        compiler.hooks.thisCompilation.tap('EmitFaviconPlugin', compilation => {
            compilation.hooks.processAssets.tap(
                {name: 'EmitFaviconPlugin', stage: compiler.webpack.Compilation.PROCESS_ASSETS_STAGE_ADDITIONAL},
                () => {
                    if (fs.existsSync(faviconPath)) {
                        compilation.emitAsset('favicon.ico', new RawSource(fs.readFileSync(faviconPath)));
                    }
                },
            );
        });
    }
}

module.exports = (_env, argv = {}) => ({
    entry: './main.js',
    output: {
        path: path.join(__dirname, 'dist'),
        filename: '[name].[contenthash].js',
        clean: true,
    },
    module: {
        rules: [
            {test: /\.(css|svg)$/, resourceQuery: /raw/, type: 'asset/source'},
            {test: /\.(mp3|png|gif|wav)$/, type: 'asset/resource'},
            {test: /\.wasm$/, type: 'asset/resource'},
            {test: /\.svg$/, resourceQuery: /url/, type: 'asset/resource'},
        ],
    },
    resolveLoader: {alias: {'./tw-load-script-as-plain-text': workerLoader, 'worker-loader': workerLoader}},
    resolve: {
        alias: {'rustwarp-addons$': fs.existsSync(addons) ? addons : false},
        fallback: {buffer: require.resolve('buffer/'), events: require.resolve('events/'), fs: false},
    },
    plugins: [
        // Scratch's archive parser and legacy importers use Webpack 4's Buffer global.
        new ProvidePlugin({Buffer: ['buffer', 'Buffer']}),
        new HtmlWebpackPlugin({template: 'index.html'}),
        new HtmlWebpackPlugin({template: 'index.html', filename: 'addons.html'}),
        new HtmlWebpackPlugin({template: 'index.html', filename: 'embed.html'}),
        new HtmlWebpackPlugin({template: 'index.html', filename: 'editor.html'}),
        new HtmlWebpackPlugin({template: 'index.html', filename: 'fullscreen.html'}),
        new EmitFaviconPlugin(),
    ],
    devServer: {
        host: '127.0.0.1',
        port: 5173,
        hot: false,
        headers: {'Document-Isolation-Policy': 'isolate-and-credentialless'},
    },
    devtool: argv.mode === 'production' ? false : 'cheap-module-source-map',
    performance: {hints: false},
});
