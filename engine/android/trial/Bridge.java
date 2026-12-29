package org.rallycut.trial;

import android.webkit.JavascriptInterface;
import android.webkit.WebView;
import org.json.*;

/** JavaScript binding matching window.go.backend.App in the desktop workbench. */
final class Bridge implements RallyCutHost.Emitter {
    private final WebView webView;
    private final RallyCutHost host;

    Bridge(WebView webView, RallyCutHost host) {
        this.webView = webView;
        this.host = host;
    }

    static String bootstrap() {
        // Injected into index.html <head> before any React module executes.
        return "window.__rcListeners={};window.__rcSeq=0;"
                + "window.__rcEmit=function(n,j){var m=window.__rcListeners[n]||{};"
                + "var v=typeof j==='string'?JSON.parse(j):j;"
                + "for(var k in m){try{m[k](v);}catch(e){RallyCutNative.debugError(String(e));}}};"
                + "window.runtime={EventsOn:function(n,cb){var id=++window.__rcSeq;"
                + "(window.__rcListeners[n]=window.__rcListeners[n]||{})[id]=cb;"
                + "return function(){delete window.__rcListeners[n][id];};},"
                + "Quit:function(){RallyCutNative.quit();}};"
                + "window.go={backend:{App:new Proxy({},{get:function(_,name){"
                + "return function(){var payload=JSON.stringify(Array.prototype.slice.call(arguments));"
                + "return new Promise(function(resolve,reject){"
                + "var out=RallyCutNative.call(String(name),payload);"
                + "if(!out){resolve(null);return;}"
                + "try{var value=JSON.parse(out);"
                + "if(value&&value.__error)reject(new Error(value.__error));else resolve(value);}"
                + "catch(e){reject(e);}});};}})}};";
    }

    @Override
    public void emit(String name, JSONObject payload) {
        String script = "window.__rcEmit&&window.__rcEmit(" + JSONObject.quote(name) + ","
                + JSONObject.quote(payload.toString()) + ");";
        webView.post(() -> webView.evaluateJavascript(script, null));
    }

    @JavascriptInterface
    public void debugError(String message) {
        android.util.Log.e("RallyCutEmitJS", "listener error: " + message);
    }

    @JavascriptInterface
    public void quit() {
        webView.post(() -> {
            android.app.Activity activity = (android.app.Activity) webView.getContext();
            activity.moveTaskToBack(true);
        });
    }

    @JavascriptInterface
    public String call(String name, String argsJson) {
        try {
            JSONArray args = new JSONArray(argsJson == null ? "[]" : argsJson);
            android.util.Log.d("RallyCutBridge", name + " (" + args.length() + ")");
            Object result = dispatch(name, args);
            if (result == null || result == JSONObject.NULL) return "null";
            return result.toString();
        } catch (Exception e) {
            String message = e.getMessage() == null ? e.toString() : e.getMessage();
            try {
                return new JSONObject().put("__error", message).toString();
            } catch (JSONException ignored) {
                return "{\"__error\":\"unknown\"}";
            }
        }
    }

    private Object dispatch(String name, JSONArray a) throws Exception {
        switch (name) {
            case "GetState": return host.getState();
            case "SetupStatus": return host.setupState();
            case "StartSetup": return host.setupState();
            case "RefreshDependencies": return host.refreshDependencies();
            case "ListRecentProjects": return host.listRecentProjects();
            case "ImportVideo": case "ImportVideos": return host.importVideos();
            case "CreateProject": return host.createProject(a.getString(0));
            case "RenameProject": return host.renameProject(a.getString(0));
            case "Undo": return host.undo();
            case "Redo": return host.redo();
            case "SelectSource": return host.selectSource(a.getString(0));
            case "ReorderSources": return host.reorderSources(strings(a.getJSONArray(0)));
            case "RemoveSource": return host.removeSource(a.getString(0));
            case "OpenProject": return host.openProjectFile();
            case "OpenRecentProject": return host.openRecentProject(a.getString(0));
            case "DeleteProject": host.deleteProject(a.getString(0)); return null;
            case "SaveProjectAs": return host.saveProjectAs();
            case "UpdateTimeline": return host.updateTimeline(a.getJSONArray(0), a.optJSONObject(1));
            case "SetExportSettings": return host.setExportSettings(a.getJSONObject(0));
            case "SetTable": {
                JSONArray bounds = a.optJSONArray(0);
                double[] values = bounds == null ? null : new double[bounds.length()];
                if (values != null) for (int i = 0; i < values.length; i++) values[i] = bounds.getDouble(i);
                return host.setTable(values);
            }
            case "SplitRally": return host.splitRallies(new String[]{a.getString(0)}, a.getDouble(1));
            case "SplitRallies": return host.splitRallies(strings(a.getJSONArray(0)), a.getDouble(1));
            case "MergeRallies": return host.mergeRallies(strings(a.getJSONArray(0)));
            case "UseAnalysisCandidates": return host.useAnalysisCandidates();
            case "StartAnalysis": return host.startAnalysis(false);
            case "StartFreshAnalysis": return host.startAnalysis(true);
            case "CancelJob": host.cancelJob(); return null;
            case "ExportHighlights": return host.exportHighlights();
            case "ImportModelWeights": return host.importModelWeights();
            case "CopyAgentBrief": return host.copyAgentBrief();
            case "RevealExport": host.revealExport(); return null;
            default: throw new UnsupportedOperationException("安卓端暂不支持：" + name);
        }
    }

    private static String[] strings(JSONArray array) throws JSONException {
        String[] out = new String[array.length()];
        for (int i = 0; i < out.length; i++) out[i] = array.getString(i);
        return out;
    }
}
