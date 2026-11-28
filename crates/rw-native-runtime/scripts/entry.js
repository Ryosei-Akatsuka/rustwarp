const VirtualMachine = require('scratch-vm');
const ScratchStorage = require('@turbowarp/scratch-storage');
const {Buffer} = require('buffer');

globalThis.Buffer = globalThis.Buffer || Buffer;
globalThis.VirtualMachine = VirtualMachine;
globalThis.ScratchStorage = ScratchStorage.ScratchStorage || ScratchStorage.default || ScratchStorage;
