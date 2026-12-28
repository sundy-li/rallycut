import org.rallycut.engine.LocalVideo;
import java.io.FileInputStream;
import java.nio.charset.StandardCharsets;
import org.json.JSONArray;
import org.json.JSONObject;

public final class Smoke {
    public static void main(String[] args) throws Exception {
        String dir = args[0] + "/";
        if (LocalVideo.verifyModel(null,dir+"sample.mp4") != -1 ||
            LocalVideo.verifyModel(dir+"libonnxruntime.so",dir+"model.onnx") != 0)
            throw new AssertionError("Model verification failed");
        System.out.println("model verification passed");
        LocalVideo.Backend backend = LocalVideo.Backend.valueOf(args[2]);
        System.out.println("requested backend=" + backend);
        for (boolean cancel : new boolean[]{true, false}) {
            LocalVideo opened;
            try {
                opened = new LocalVideo(dir + "libonnxruntime.so", dir + "model.onnx",backend);
            } catch (java.io.IOException unavailable) {
                if (backend != LocalVideo.Backend.NNAPI_STRICT || !cancel) throw unavailable;
                System.err.println("NNAPI strict session unavailable: " + unavailable.getMessage());
                System.exit(3);
                return;
            }
            try (LocalVideo engine = opened; FileInputStream file = new FileInputStream(dir + "sample.mp4")) {
                int[] reports = {0,0};
                long start = System.nanoTime();
                byte[] output;
                try {
                    output = engine.analyze(file.getFD(), (pts, duration) -> {
                        reports[0]++;
                        if (cancel) engine.cancel();
                        else {
                            byte[] snapshot = engine.preview();
                            if (snapshot != null) {
                                try {
                                    JSONObject live = new JSONObject(new String(snapshot, StandardCharsets.UTF_8));
                                    live.getJSONArray("tracks"); live.getJSONArray("rallies"); reports[1]++;
                                } catch (org.json.JSONException e) { throw new AssertionError(e); }
                            }
                        }
                    });
                    if (cancel) throw new AssertionError("cancel ignored");
                } catch (InterruptedException interrupted) {
                    if (!cancel || reports[0] != 1) throw interrupted;
                    System.out.println("cancellation passed");
                    continue;
                }
                double seconds = (System.nanoTime() - start) / 1e9;
                java.nio.file.Files.write(new java.io.File(dir + "result.json").toPath(), output);
                byte[] digest = java.security.MessageDigest.getInstance("SHA-256").digest(output);
                System.out.println("seconds=" + seconds + " result=" + new java.math.BigInteger(1, digest).toString(16));
                JSONObject result = new JSONObject(new String(output, StandardCharsets.UTF_8));
                int frames = result.getInt("sampled_frames");
                int tracks=result.getJSONArray("tracks").length(), rallies=result.getJSONArray("rallies").length();
                System.out.println("tracks="+tracks+", rallies="+rallies);
                if (args[3].equals("1") && (frames<850 || tracks==0 || rallies==0)) throw new AssertionError("Incomplete demo analysis");
                int impacts = result.optInt("audio_impacts", -1);
                if (args[1].equals("0") ? impacts < 1 : impacts != -1) throw new AssertionError("Unexpected audio: " + impacts);
                System.out.println("audio impacts=" + impacts);
                System.out.println("previews=" + reports[1]);
                if (frames < 3 || reports[0] < 2 || reports[1] == 0) throw new AssertionError(result.toString());
                String request = "{\"duration\":5,\"rallies\":[{\"selected\":true,\"id\":\"a\",\"start\":1,\"end\":3}]}";
                try {
                    LocalVideo.plan(request.replace("true", "false").getBytes(StandardCharsets.UTF_8));
                    throw new AssertionError("empty selection accepted");
                } catch (java.io.IOException expected) { /* no selected rallies */ }
                byte[] plan = LocalVideo.plan(request.getBytes(StandardCharsets.UTF_8));
                if (new JSONArray(new String(plan, StandardCharsets.UTF_8)).length()!=1) throw new AssertionError();
                System.out.println("analysis and plan passed: frames="+frames+", progress="+reports[0]+", detections="+result.getInt("detection_frames"));
            }
        }
    }
}
