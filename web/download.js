export function download(blob, filename) {
    const link = document.createElement('a');
    const url = URL.createObjectURL(blob);
    link.href = url;
    link.download = filename;
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function withExtension(name, extension) {
    return name.toLowerCase().endsWith(extension) ? name : `${name}${extension}`;
}
