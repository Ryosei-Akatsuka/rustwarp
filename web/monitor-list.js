import {download} from './download.js';

function parseRows(text, delimiter) {
    const rows = [[]];
    let field = '';
    let quoted = false;
    for (let i = 0; i < text.length; i++) {
        const char = text[i];
        if (char === '"' && (quoted || field === '')) {
            if (quoted && text[i + 1] === '"') {
                field += '"';
                i++;
            } else {
                quoted = !quoted;
            }
        } else if (!quoted && (char === delimiter || char === '\n')) {
            rows.at(-1).push(field);
            field = '';
            if (char === '\n') rows.push([]);
        } else {
            field += char;
        }
    }
    rows.at(-1).push(field);
    return rows;
}

export function importList(onValues, reportError) {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.csv,.tsv,.txt';
    input.onchange = async () => {
        try {
            const text = (await input.files[0].text()).replace(/\r\n?/g, '\n');
            const candidates = [',', '\t', ';', '|'].map(delimiter => parseRows(text, delimiter));
            const rows = candidates.find(candidate => candidate[0].length > 1 &&
                candidate.slice(0, 10).every(row => row.length === candidate[0].length || row.length === 1));
            const columns = rows?.[0].length ?? 1;
            const column = columns > 1 ? parseInt(window.prompt(`Which column should be used (1-${columns})?`), 10) : NaN;
            onValues(Number.isNaN(column) ? text.split('\n') :
                rows.map(row => row[column - 1]).filter(value => typeof value === 'string'));
        } catch (error) {
            reportError(error, 'Import list');
        }
    };
    input.click();
}

export function exportList(variable) {
    download(new Blob([variable.value.join('\r\n')], {type: 'text/plain;charset=utf-8'}), `${variable.name}.txt`);
}
