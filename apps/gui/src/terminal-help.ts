// Match messages across PTY chunks without logging or persisting the transcript.
export function terminalHintDetector() {
  let tail = "";
  let shown = false;
  return (chunk: string) => {
    if (shown) return "";
    tail = (tail + chunk).replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, "").slice(-2048);
    const checks: [RegExp, string][] = [
      [/model is not supported when using|model_not_found|unknown model|model is not available for/i,
        "当前账号不支持所选模型。请从上方选择可用模型，然后在终端重新提问。"],
      [/not logged in|please set an auth method|authentication required/i,
        "请先在系统终端登录这个 CLI，再点「重新启动」。"],
      [/no credits remaining|insufficient_quota/i,
        "账户额度不足。请检查余额，或在上方选择有额度的模型。"],
      [/your IP address is not allowed/i,
        "服务拒绝了当前网络地址。请联系服务管理员确认允许的访问范围。"],
    ];
    for (const [pattern, hint] of checks) {
      if (pattern.test(tail)) {
        shown = true;
        tail = "";
        return hint;
      }
    }
    return "";
  };
}
