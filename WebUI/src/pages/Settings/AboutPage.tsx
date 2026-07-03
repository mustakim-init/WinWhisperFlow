import React from 'react';
import { APP_VERSION } from '../../lib/version';
import { ExternalLink, RefreshCw, Download, RotateCw, CheckCircle, AlertCircle, Bug, Code, Info } from 'lucide-react';
import { send } from '../../bridge/ipc';
import { Button } from '../../components/ui/Button';
import { Progress } from '../../components/ui/Progress';
import { useStore } from '../../hooks/useStore';

export function AboutPage() {
  const store = useStore();
  const [checked, setChecked] = React.useState(false);

  const handleCheck = () => {
    setChecked(true);
    send({ type: 'check_for_updates' });
  };

  const handleDownload = () => {
    send({ type: 'download_update' });
  };

  const handleApply = () => {
    send({ type: 'apply_update' });
  };

  const isUpToDate = checked && !store.updateAvailable;
  const hasUpdate = store.updateAvailable && store.updateVersion;

  return (
    <div className="max-w-lg mx-auto space-y-6 py-4">
      {/* Hero */}
      <div className="text-center space-y-4">
        <div className="w-16 h-16 rounded-2xl bg-accent/15 flex items-center justify-center mx-auto shadow-sm">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" className="w-8 h-8 text-accent">
            <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z" />
            <path d="M19 10v2a7 7 0 0 1-14 0v-2" />
            <line x1="12" x2="12" y1="19" y2="22" />
          </svg>
        </div>
        <div>
          <h1 className="text-xl font-bold">WinWhisper Flow</h1>
          <div className="flex items-center justify-center gap-2 mt-1">
            <span className="text-xs font-mono bg-muted/60 text-muted-foreground rounded-md px-2 py-0.5">v{APP_VERSION}</span>
          </div>
          <p className="text-sm text-muted-foreground mt-3 leading-relaxed max-w-sm mx-auto">
            Local speech-to-text for Windows 11. Everything runs on your machine — no data leaves your computer.
          </p>
        </div>
      </div>

      {/* Updates */}
      <div className="rounded-xl border border-border bg-card p-5 space-y-4">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-sm font-semibold">Updates</h2>
            <p className="text-xs text-muted-foreground mt-0.5">Current version: {APP_VERSION}</p>
          </div>
          {!store.updateDownloading && !store.updateReady && (
            <Button
              variant="outline"
              size="sm"
              onClick={handleCheck}
              disabled={store.updateDownloading}
              className="gap-1.5 text-xs shrink-0"
            >
              <RefreshCw size={12} />
              {checked && !hasUpdate ? 'Check again' : 'Check for updates'}
            </Button>
          )}
        </div>

        {isUpToDate && (
          <div className="flex items-center gap-2 text-xs text-success bg-success/5 rounded-lg px-3 py-2">
            <CheckCircle size={14} />
            <span>You're up to date</span>
          </div>
        )}

        {hasUpdate && !store.updateDownloading && !store.updateReady && (
          <div className="flex items-center justify-between bg-accent/5 rounded-lg px-3 py-2">
            <div className="flex items-center gap-2 text-xs text-accent">
              <Download size={14} />
              <span>Update available: v{store.updateVersion}</span>
            </div>
            <Button variant="default" size="sm" onClick={handleDownload} className="gap-1.5 text-xs">
              <Download size={12} />
              Download
            </Button>
          </div>
        )}

        {store.updateDownloading && (
          <div className="space-y-2 bg-muted/30 rounded-lg px-3 py-2">
            <div className="flex items-center gap-2 text-xs text-muted-foreground">
              <RefreshCw size={14} className="animate-spin" />
              <span>Downloading update...</span>
            </div>
            <Progress value={store.updateProgress * 100} className="h-1.5" />
            <span className="text-[11px] text-muted-foreground">{Math.round(store.updateProgress * 100)}%</span>
          </div>
        )}

        {store.updateReady && (
          <div className="flex items-center justify-between bg-success/5 rounded-lg px-3 py-2">
            <div className="flex items-center gap-2 text-xs text-success">
              <CheckCircle size={14} />
              <span>Update ready to install</span>
            </div>
            <Button variant="default" size="sm" onClick={handleApply} className="gap-1.5 text-xs">
              <RotateCw size={12} />
              Restart & update
            </Button>
          </div>
        )}

        {store.updateError && (
          <div className="flex items-center gap-2 text-xs text-destructive bg-destructive/5 rounded-lg px-3 py-2">
            <AlertCircle size={14} />
            <span>Update failed: {store.updateError}</span>
          </div>
        )}
      </div>

      {/* Resources */}
      <div className="rounded-xl border border-border bg-card divide-y divide-border/40">
        <a
          href="#"
          onClick={(e) => { e.preventDefault(); send({ type: 'open_url', url: 'https://github.com/mustakim-init/WinWhisperFlow' }); }}
          className="flex items-center gap-3 px-5 py-3.5 hover:bg-muted/20 transition-colors"
        >
          <Code size={16} className="text-muted-foreground shrink-0" />
          <div className="flex-1 min-w-0">
            <p className="text-sm font-medium">Source code</p>
            <p className="text-xs text-muted-foreground mt-0.5">View on GitHub</p>
          </div>
          <ExternalLink size={14} className="text-muted-foreground/40 shrink-0" />
        </a>
        <a
          href="#"
          onClick={(e) => { e.preventDefault(); send({ type: 'open_url', url: 'https://github.com/mustakim-init/WinWhisperFlow/issues' }); }}
          className="flex items-center gap-3 px-5 py-3.5 hover:bg-muted/20 transition-colors"
        >
          <Bug size={16} className="text-muted-foreground shrink-0" />
          <div className="flex-1 min-w-0">
            <p className="text-sm font-medium">Report an issue</p>
            <p className="text-xs text-muted-foreground mt-0.5">Open a GitHub issue</p>
          </div>
          <ExternalLink size={14} className="text-muted-foreground/40 shrink-0" />
        </a>
        <div className="flex items-center gap-3 px-5 py-3.5">
          <Info size={16} className="text-muted-foreground shrink-0" />
          <div className="flex-1 min-w-0">
            <p className="text-sm font-medium">License</p>
            <p className="text-xs text-muted-foreground mt-0.5">Non-Commercial (free) / Commercial (paid)</p>
          </div>
        </div>
      </div>

      {/* Tech footer */}
      <p className="text-xs text-muted-foreground/40 text-center leading-relaxed">
        Built with .NET 8, NAudio, WebView2, and faster-whisper.
      </p>
    </div>
  );
}
