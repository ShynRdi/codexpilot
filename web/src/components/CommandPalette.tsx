import { Check, ChevronRight, Command, LockKeyhole, Search, X } from "lucide-react";
import { NativeCommand, commandMatches } from "../lib/nativeCommands";

type Props = {
  commands: NativeCommand[];
  query: string;
  onQuery: (query: string) => void;
  onSelect: (command: NativeCommand) => void;
  onClose: () => void;
};

export function CommandPalette({ commands, query, onQuery, onSelect, onClose }: Props) {
  const available = commands.filter((command) => commandMatches(command, query));
  const groups = available.reduce<Record<string, NativeCommand[]>>((result, command) => {
    (result[command.category] ||= []).push(command);
    return result;
  }, {});
  return <div className="command-popover" role="dialog" aria-label="Native Codex commands">
    <div className="command-popover-head"><span className="command-title"><Command size={15} /> Native commands</span><button className="icon-button" onClick={onClose} aria-label="Close commands"><X size={16} /></button></div>
    <label className="command-search"><Search size={15} /><input autoFocus value={query} onChange={(event) => onQuery(event.target.value)} onKeyDown={(event) => { if (event.key === "Escape") { event.preventDefault(); onClose(); } }} placeholder="Search commands" /><kbd>esc</kbd></label>
    <div className="command-list">{Object.entries(groups).map(([category, items]) => <section key={category} className="command-group"><span className="command-group-label">{category}</span>{items.map((command) => <button key={command.name} className="command-item" onClick={() => onSelect(command)} disabled={command.support !== "nativeRpc" && command.support !== "clientSide"}><span className="command-item-icon">{command.support === "nativeRpc" ? <ChevronRight size={15} /> : command.support === "clientSide" ? <Check size={15} /> : <LockKeyhole size={14} />}</span><span className="command-item-copy"><strong>/{command.name}</strong><small>{command.description}</small>{command.limitation && <em>{command.limitation}</em>}</span><span className={`command-support ${command.support}`}>{command.support === "nativeRpc" ? "Native" : command.support === "clientSide" ? "View" : "Unavailable"}</span></button>)}</section>)}{!available.length && <div className="command-empty">No matching command.</div>}</div>
    <div className="command-popover-foot">Only verified native operations appear as actions.</div>
  </div>;
}
