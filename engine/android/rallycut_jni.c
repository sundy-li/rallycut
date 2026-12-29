#include <jni.h>
#include <stdlib.h>
#include <limits.h>
#define RC_WITH_ORT
#include "rallycut.h"

typedef struct { RcSession *session; void *model; } Video;
#define FN(name) Java_org_rallycut_engine_LocalVideo_##name

// Same candidate filters as the desktop app; see Postprocess in backend/analysis/model.go.
JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm,void *reserved) {
    setenv("RALLYCUT_HOTSPOTS","1",1);
    setenv("RALLYCUT_TABLE","1",1);
    return JNI_VERSION_1_6;
}
JNIEXPORT jint JNICALL FN(verify)(JNIEnv *e,jclass cls,jbyteArray library,jbyteArray model) {
    if (!model) return -1;
    jsize n=library?(*e)->GetArrayLength(e,library):0,m=(*e)->GetArrayLength(e,model);
    if (n>4096 || m<=0 || m>4096) return -1;
    char a[4097]={0}, b[4097]={0};
    if (library) (*e)->GetByteArrayRegion(e,library,0,n,(jbyte*)a);
    (*e)->GetByteArrayRegion(e,model,0,m,(jbyte*)b);
    if ((*e)->ExceptionCheck(e)) return -1;
    return rc_ort_verify(library?a:NULL,b);
}
JNIEXPORT jlong JNICALL FN(open)(JNIEnv *e,jclass cls,jbyteArray library,jbyteArray model,jint backend) {
    if (!library || !model) return 0;
    jsize n=(*e)->GetArrayLength(e,library),m=(*e)->GetArrayLength(e,model);
    if (n<=0 || m<=0 || n>4096 || m>4096) return 0;
    char a[4097]={0}, b[4097]={0};
    (*e)->GetByteArrayRegion(e,library,0,n,(jbyte*)a);
    (*e)->GetByteArrayRegion(e,model,0,m,(jbyte*)b);
    if ((*e)->ExceptionCheck(e)) return 0;
    Video *v=calloc(1,sizeof(Video));
    if (!v) return 0;
    v->model=rc_ort_open_backend(a,b,backend);
    if (!v->model) {free(v);return 0;}
    v->session=rc_session_new();
    return (jlong)(intptr_t)v;
}
JNIEXPORT jint JNICALL FN(tableBounds)(JNIEnv *e,jclass cls,jlong handle,jdoubleArray bounds){
    Video *v=(Video*)(intptr_t)handle;
    if (!v) return -1;
    if (!bounds) return rc_session_table_bounds(v->session,NULL,0);
    jsize n=(*e)->GetArrayLength(e,bounds);
    if (n!=0 && n!=4) return -1;
    jdouble b[4]={0,0,0,0};
    if (n>0) {
        (*e)->GetDoubleArrayRegion(e,bounds,0,n,b);
        if ((*e)->ExceptionCheck(e)) return -1;
    }
    return rc_session_table_bounds(v->session,b,(size_t)n);
}
JNIEXPORT jint JNICALL FN(frame)(JNIEnv *e,jclass cls,jlong handle,jdouble pts,jint w,jint h,
        jint left,jint top,jint color,jobject y,jint ys,jint yp,jobject u,jint us,jint up,jobject cr,jint vs,jint vp){
    Video *v=(Video*)(intptr_t)handle;
    if (!v || w<=0 || h<=0 || left<0 || top<0) return -1;
    RcYuv src={.left=left,.top=top,.color=(uint32_t)color};
    jobject buffers[]={y,u,cr};
    jint rows[]={ys,us,vs}, pixels[]={yp,up,vp};
    for(int i=0;i<3;i++) {
        if(!buffers[i] || rows[i]<=0 || pixels[i]<=0) return -1;
        jlong size=(*e)->GetDirectBufferCapacity(e,buffers[i]);
        if(size<=0) return -1;
        src.planes[i]=(RcPlane){(*e)->GetDirectBufferAddress(e,buffers[i]),size,rows[i],pixels[i]};
    }
    return rc_session_yuv420(v->session,pts,w,h,&src,v->model,rc_ort_predict);
}
JNIEXPORT jlong JNICALL FN(audioSession)(JNIEnv *e,jclass cls){
    return (jlong)(intptr_t)rc_session_new();
}
JNIEXPORT jint JNICALL FN(finishAudio)(JNIEnv *e,jclass cls,jlong handle,jlong audio){
    Video *v=(Video*)(intptr_t)handle;
    RcSession *src=(RcSession*)(intptr_t)audio;
    int result=v?rc_session_take_audio(v->session,src):0;
    rc_session_free(src);
    return result;
}
JNIEXPORT jint JNICALL FN(pcm)(JNIEnv *e,jclass cls,jlong handle,jdouble pts,jint rate,jint channels,jobject data){
    RcSession *audio=(RcSession*)(intptr_t)handle;
    if (!audio || !data) return -1;
    jlong size=(*e)->GetDirectBufferCapacity(e,data);
    if (size<=0) return -1;
    return rc_session_pcm(audio,pts,rate,channels,(*e)->GetDirectBufferAddress(e,data),size);
}
JNIEXPORT jbyteArray JNICALL FN(result)(JNIEnv *e,jclass cls,jlong handle,jint operation,jbyteArray json){
    Video *v=(Video*)(intptr_t)handle;
    if (!v || !json) return NULL;
    jsize n=(*e)->GetArrayLength(e,json);
    jbyte *src=(*e)->GetByteArrayElements(e,json,NULL);
    if (!src) return NULL;
    size_t len=0;
    const uint8_t *data=rc_session_result(v->session,operation,(const uint8_t*)src,n,&len);
    (*e)->ReleaseByteArrayElements(e,json,src,JNI_ABORT);
    if (!data || len>INT_MAX) return NULL;
    jbyteArray out=(*e)->NewByteArray(e,(jsize)len);
    if (out) (*e)->SetByteArrayRegion(e,out,0,(jsize)len,(const jbyte*)data);
    return out;
}
JNIEXPORT jbyteArray JNICALL FN(editPlan)(JNIEnv *e,jclass cls,jbyteArray json){
    Video v={.session=rc_session_new()};
    if(!v.session) return NULL;
    jbyteArray out=FN(result)(e,cls,(jlong)(intptr_t)&v,1,json);
    rc_session_free(v.session);
    return out;
}
JNIEXPORT void JNICALL FN(closeNative)(JNIEnv *e,jclass cls,jlong handle){
    Video *v=(Video*)(intptr_t)handle;
    if (v) {rc_session_free(v->session);rc_ort_close(v->model);free(v);}
}
