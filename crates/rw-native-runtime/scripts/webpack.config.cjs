const path = require('node:path');
const fs = require('node:fs');

const nodeModulesDir = process.env.RW_WEB_NODE_MODULES ||
    [
        path.resolve(__dirname, '../../../web/node_modules'),
        '/Users/dia/.t3/projects/rustwarp/web/node_modules',
    ].find(p => fs.existsSync(p));

if (!nodeModulesDir) {
    throw new Error('Could not find web/node_modules; set RW_WEB_NODE_MODULES or run npm ci in web/');
}

const webpack = require(path.join(nodeModulesDir, 'webpack'));
const stubWorkerLoader = path.join(__dirname, 'stub-worker-loader.cjs');
const emptyAssetLoader = path.join(__dirname, 'empty-asset-loader.cjs');
const textEncodingShim = path.join(__dirname, 'text-encoding-shim.cjs');

module.exports = {
    mode: 'production',
    target: 'webworker',
    entry: path.join(__dirname, 'entry.js'),
    output: {
        path: path.resolve(__dirname, '../js'),
        filename: 'scratch-vm.bundle.js',
        iife: true,
    },
    resolve: {
        modules: [nodeModulesDir, 'node_modules'],
        alias: {
            'text-encoding$': textEncodingShim,
        },
        fallback: {
            buffer: require.resolve('buffer/', {paths: [nodeModulesDir]}),
            events: require.resolve('events/', {paths: [nodeModulesDir]}),
            fs: false,
            path: false,
            crypto: false,
            stream: false,
            util: false,
        },
    },
    resolveLoader: {
        modules: [nodeModulesDir, 'node_modules'],
        alias: {
            './tw-load-script-as-plain-text': stubWorkerLoader,
            'worker-loader': stubWorkerLoader,
        },
    },
    module: {
        rules: [
            {test: /\.(mp3|png|gif|wav|svg)$/, loader: emptyAssetLoader},
        ],
    },
    plugins: [
        new webpack.ProvidePlugin({
            Buffer: ['buffer', 'Buffer'],
        }),
        new webpack.optimize.LimitChunkCountPlugin({
            maxChunks: 1,
        }),
    ],
    devtool: false,
    optimization: {
        minimize: true,
    },
    performance: {hints: false},
};
