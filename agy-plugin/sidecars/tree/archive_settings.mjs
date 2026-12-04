import { randomBytes, createHash } from "node:crypto";
import path from "node:path";
import { existsSync } from "node:fs";

const hash = (s) => createHash("sha256").update(s).digest("hex");
const fail = () => new Error("归档位置预览已失效，请重新预览后确认。");
export class ArchiveSettings {
  constructor({ run, binary, native, home, platform = process.platform, now = Date.now }) {
    Object.assign(this, { run, binary, native, home, now });
    this.nativePickerAvailable = platform === "win32" && existsSync(native);
    this.plans = new Map();
    this.generations = new Map();
    this.generation = 0;
    this.applying = false;
    this.picking = false;
  }
  async settings() {
    return { ...await this.run(["archive", "settings"]), nativePickerAvailable: this.nativePickerAvailable };
  }
  async browse() {
    if (!this.nativePickerAvailable) return { cancelled: false, supported: false, reason: "当前平台请直接输入或粘贴绝对文件夹路径。" };
    if (this.picking) throw new Error("文件夹选择器已经打开。");
    this.picking = true;
    try {
      const settings = await this.settings();
      return await this.run(["pick-folder", "--initial", settings.archiveRoot], undefined,
        { binary: this.native, timeout: 300000 });
    } finally { this.picking = false; }
  }
  async plan(data, workspaces) {
    if (typeof data.archiveRoot !== "string" || data.archiveRoot.length > 32768 || /[\0\r\n]/.test(data.archiveRoot))
      throw new Error("请输入有效的绝对归档文件夹路径。");
    const generation = ++this.generation;
    this.generations.set(data.conversationId, generation);
    if (this.generations.size > 64) this.generations.delete(this.generations.keys().next().value);
    for (const [token, plan] of this.plans) if (plan.expiresAt <= this.now() || plan.owner === data.conversationId) this.plans.delete(token);
    if (this.plans.size >= 32) throw new Error("待确认的设置过多，请稍后重新打开设置。");
    const args = ["archive", "preview", data.archiveRoot];
    for (const workspace of workspaces) args.push("--workspace", workspace);
    const result = await this.run(args, undefined, { maxBuffer: 16 * 1024 * 1024 });
    if (this.generations.get(data.conversationId) !== generation) throw fail();
    const bytes = JSON.stringify(result.plan);
    const token = randomBytes(32).toString("hex"), expiresAt = this.now() + 300000;
    const summary = JSON.stringify(result.summary), owner = data.conversationId;
    this.plans.set(token, { bytes, digest: hash(JSON.stringify([bytes, summary, owner, expiresAt])), summary, owner, expiresAt });
    return { ...result.summary, planId: token, expiresAt };
  }
  async apply(data) {
    if (Object.keys(data).some((key) => !["planId", "conversationId", "workspacePaths"].includes(key)))
      throw new Error("归档保存只接受已预览的 planId。");
    if (this.applying) throw new Error("另一项归档迁移正在进行，请稍后重试。");
    const plan = this.plans.get(data.planId);
    this.plans.delete(data.planId);
    if (!plan || plan.expiresAt <= this.now() || plan.owner !== data.conversationId
      || hash(JSON.stringify([plan.bytes, plan.summary, plan.owner, plan.expiresAt])) !== plan.digest) throw fail();
    this.applying = true;
    try {
      return await this.run(["archive", "migrate-apply", "-", "--backup-dir", path.join(this.home, "backups")],
        undefined, { stdin: plan.bytes, timeout: 0 });
    } catch (error) {
      throw new Error(`${error.message} 请刷新设置并重新预览；原归档文件保留。`);
    } finally { this.applying = false; }
  }
  close() { this.plans.clear(); this.generations.clear(); }
}
