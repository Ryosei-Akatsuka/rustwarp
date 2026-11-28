// Headless V8 loader stub for scratch-vm's browser worker loaders.
module.exports.pitch = function () {
    return 'module.exports = function () { throw new Error("Sandboxed extension workers are not enabled in Stage 1 headless native runtime"); };';
};
