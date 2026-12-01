import { useEffect, useState } from "react";
import { Mic, MicOff, Phone, PhoneOff, X } from "lucide-react";
import { api, on, type PanelCall } from "../lib/api";
import { formatDuration } from "../lib/model";
import { Avatar } from "../lib/ui";

/** The floating call window (its own small web view): shown when the main window is out of sight. */
export function CallPanel() {
  const [call, setCall] = useState<PanelCall | null>(null);
  const [, tick] = useState(0);
  useEffect(() => {
    document.body.classList.add("panel-body");
    api.callPanelState().then(setCall);
    const off = on<PanelCall | null>("call_panel", setCall);
    return () => { off.then((u) => u()); };
  }, []);
  const running = call?.state === "ACTIVE" || call?.state === "HOLDING";
  useEffect(() => { if (!running) return; const t = setInterval(() => tick((x) => x + 1), 1000); return () => clearInterval(t); }, [running]);
  useEffect(() => {
    if (!call || call.theme === "system") document.documentElement.removeAttribute("data-theme");
    else document.documentElement.setAttribute("data-theme", call.theme);
  }, [call?.theme]);
  if (!call) return null;
  const ringing = call.state === "RINGING_INCOMING";
  const status = ringing ? "Incoming call" : call.state === "DIALING_OUTGOING" ? "Calling…" : formatDuration((Date.now() - call.startedAt) / 1000);
  return (
    <div className="callpanel">
      <button className="icon px" title="Hide for this call" onClick={() => api.callPanelAction("DISMISS")}><X size={13} /></button>
      <div className="pmain" title="Open PhonePigeon" onClick={() => api.showMain()}>
        {call.photo ? <div className="avatar" style={{ width: 48, height: 48 }}><img src={`data:image/jpeg;base64,${call.photo}`} alt="" /></div> : <Avatar name={call.name} size={48} />}
        <div className="grow" style={{ minWidth: 0 }}>
          <div className="title">{call.name}</div>
          {call.number && <div className="small muted">{call.number}</div>}
          <div className="small muted">{status}{call.sim ? ` · ${call.sim}` : ""}</div>
        </div>
      </div>
      {ringing ? (<>
        <button className="pbtn red" title="Decline" aria-label="Decline" onClick={() => api.callPanelAction("REJECT")}><PhoneOff size={18} /></button>
        <button className="pbtn green" title="Answer" aria-label="Answer" onClick={() => api.callPanelAction("ANSWER")}><Phone size={18} fill="currentColor" /></button>
      </>) : (<>
        <button className="pbtn" title={call.muted ? "Unmute" : "Mute"} aria-label={call.muted ? "Unmute" : "Mute"} onClick={() => api.callPanelAction("TOGGLE_MUTE")}>{call.muted ? <MicOff size={18} /> : <Mic size={18} />}</button>
        <button className="pbtn red" title="End call" aria-label="End call" onClick={() => api.callPanelAction("END_CALL")}><PhoneOff size={18} /></button>
      </>)}
    </div>
  );
}
