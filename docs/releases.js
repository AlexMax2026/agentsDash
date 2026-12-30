// Published releases, newest first. Keep this empty until the first release is public.
// Each entry has tag, date, notes, optional notesZh, mac (Modern), optional macClassic, windows and source.
// Each asset has name, size (bytes) and sha256 (lowercase hex), or is null.
// Each Mac edition needs signing (adhoc or notarized), minimum and islandMinimum.
// Windows needs signing (unsigned or signed). Attach SHA256SUMS too.
// The offline preview generator supplies its own data in a separate folder.
const releases = [];
