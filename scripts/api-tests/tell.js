// Where the runner writes its results.
const fs = require('node:fs'), path = require('node:path');

const place = name => path.join(__dirname, '..', name);
exports.tell = row => fs.appendFileSync(place('results.jsonl'), JSON.stringify(row) + '\n');
exports.begin = title => fs.writeFileSync(place('now.txt'), title);
exports.lost = act => process.on('unhandledRejection', act);
