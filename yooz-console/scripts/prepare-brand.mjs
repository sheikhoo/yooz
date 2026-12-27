import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import sharp from "sharp";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const brand = path.join(root, "public", "brand");
const showcase = path.join(brand, "identity-board.jpg");
const poster = path.join(brand, "poster.jpg");

function pngToIco(png, size) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(1, 4);
  const entry = Buffer.alloc(16);
  entry.writeUInt8(size >= 256 ? 0 : size, 0);
  entry.writeUInt8(size >= 256 ? 0 : size, 1);
  entry.writeUInt16LE(1, 4);
  entry.writeUInt16LE(32, 6);
  entry.writeUInt32LE(png.length, 8);
  entry.writeUInt32LE(22, 12);
  return Buffer.concat([header, entry, png]);
}

fs.mkdirSync(brand, { recursive: true });
if (!fs.existsSync(showcase) || !fs.existsSync(poster)) {
  throw new Error("Copy the brand source images into public/brand first.");
}

await sharp(showcase)
  .extract({ left: 20, top: 40, width: 984, height: 300 })
  .png()
  .toFile(path.join(brand, "lockup.png"));
await sharp(showcase)
  .extract({ left: 300, top: 418, width: 430, height: 140 })
  .png()
  .toFile(path.join(brand, "mini-logo.png"));
await sharp(showcase)
  .extract({ left: 82, top: 412, width: 196, height: 176 })
  .png()
  .toFile(path.join(brand, "app-icon.png"));

const fav = await sharp(showcase)
  .extract({ left: 798, top: 412, width: 160, height: 160 })
  .resize(192, 192)
  .png()
  .toBuffer();
fs.writeFileSync(path.join(brand, "favicon.png"), fav);
const fav32 = await sharp(fav).resize(32, 32).png().toBuffer();
fs.writeFileSync(path.join(root, "src", "app", "favicon.ico"), pngToIco(fav32, 32));
await sharp(fav).resize(180, 180).png().toFile(path.join(root, "src", "app", "apple-icon.png"));
await sharp(fav).resize(192, 192).png().toFile(path.join(root, "src", "app", "icon.png"));

for (const name of ["lockup.png", "mini-logo.png", "app-icon.png", "favicon.png"]) {
  const metadata = await sharp(path.join(brand, name)).metadata();
  console.log(`${name} ${metadata.width}x${metadata.height}`);
}
