import { readFileSync } from "node:fs";

/** A WAV file's samples, one list for all channels together. */
export function readWav(path) {
  const b = readFileSync(path);
  let at = 12;
  let format;
  let data;
  while (at < b.length) {
    const id = b.toString("ascii", at, at + 4);
    const size = b.readUInt32LE(at + 4);
    if (id === "fmt ") {
      format = {
        float: b.readUInt16LE(at + 8) === 3,
        channels: b.readUInt16LE(at + 10),
        rate: b.readUInt32LE(at + 12),
        bytes: b.readUInt16LE(at + 22) / 8,
      };
    }
    if (id === "data") data = b.subarray(at + 8, at + 8 + size);
    at += 8 + size + (size % 2);
  }
  const { float, channels, rate, bytes } = format;
  const sample = (i) => {
    if (float) return data.readFloatLE(i);
    if (bytes === 2) return data.readInt16LE(i) / 2 ** 15;
    return data.readInt32LE(i) / 2 ** 31;
  };
  const mono = new Float32Array(Math.floor(data.length / (bytes * channels)));
  for (let i = 0; i < mono.length; i++) {
    let sum = 0;
    for (let c = 0; c < channels; c++) {
      sum += sample((i * channels + c) * bytes);
    }
    mono[i] = sum / channels;
  }
  return { mono, rate, channels };
}

/** 16-bit, one channel. */
export function wavOf(samples, rate) {
  const data = Buffer.alloc(samples.length * 2);
  samples.forEach((v, i) => {
    const whole = Math.round(Math.max(-1, Math.min(1, v)) * 32767);
    data.writeInt16LE(whole, i * 2);
  });
  const head = Buffer.alloc(44);
  head.write("RIFF", 0);
  head.writeUInt32LE(36 + data.length, 4);
  head.write("WAVEfmt ", 8);
  head.writeUInt32LE(16, 16);
  head.writeUInt16LE(1, 20);
  head.writeUInt16LE(1, 22);
  head.writeUInt32LE(rate, 24);
  head.writeUInt32LE(rate * 2, 28);
  head.writeUInt16LE(2, 32);
  head.writeUInt16LE(16, 34);
  head.write("data", 36);
  head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
}
