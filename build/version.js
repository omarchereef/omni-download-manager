// ODM's version. Cargo.toml is the only place where it is written.
const text = require('fs').readFileSync(require('path').join(__dirname, '../Cargo.toml'), 'utf8');
module.exports = /^version = "(.+)"/m.exec(text)[1];
