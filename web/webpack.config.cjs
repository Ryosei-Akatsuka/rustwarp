const path = require('node:path');
const fs = require('node:fs');
const {ProvidePlugin, sources: {RawSource}} = require('webpack');
const HtmlWebpackPlugin = require('html-webpack-plugin');

const addons = path.join(__dirname, 'addons', 'index.js');
const workerLoader = path.join(__dirname, 'worker-source-loader.cjs');

const STATIC_ASSETS = [
    ['favicon.ico', path.join(__dirname, 'favicon.ico')],
    ['_headers', path.join(__dirname, '_headers')],
    ['sw.js', path.join(__dirname, 'sw.js')],
    ['og-card.png', path.join(__dirname, 'og-card.png')],
];

class EmitStaticAssetsPlugin {
    apply(compiler) {
        compiler.hooks.thisCompilation.tap('EmitStaticAssetsPlugin', compilation => {
            compilation.hooks.processAssets.tap(
                {name: 'EmitStaticAssetsPlugin', stage: compiler.webpack.Compilation.PROCESS_ASSETS_STAGE_ADDITIONAL},
                () => {
                    for (const [assetName, filePath] of STATIC_ASSETS) {
                        if (fs.existsSync(filePath)) {
                            compilation.emitAsset(assetName, new RawSource(fs.readFileSync(filePath)));
                        }
                    }
                },
            );
        });
    }
}

const htmlPages = [
    'index.html',
    'addons.html',
    'embed.html',
    'editor.html',
    'fullscreen.html',
];

module.exports = (_env, argv = {}) => ({
    entry: {
        'early-preload': './early-preload.js',
        main: './main.js',
    },
    output: {
        path: path.join(__dirname, 'dist'),
        filename: '[name].[contenthash].js',
        clean: true,
    },
    module: {
        rules: [
            {test: /\.(css|svg)$/, resourceQuery: /raw/, type: 'asset/source'},
            {test: /\.(mp3|png|gif|wav)$/, type: 'asset/resource'},
            {
                test: /\.wasm\.gz$/,
                type: 'asset/resource',
                generator: {filename: 'rw_app_bg.[contenthash].wasm.gz'},
            },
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
        ...htmlPages.map(filename => new HtmlWebpackPlugin({
            template: 'index.html',
            filename,
            chunks: ['early-preload', 'main'],
            chunksSortMode: 'manual',
        })),
        new EmitStaticAssetsPlugin(),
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
