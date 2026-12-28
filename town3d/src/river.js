import * as T from 'three'

// The static shoreline only needs a new reflected view when the camera moves.
export function river(scene, renderer) {
  const reflection = new T.WebGLRenderTarget(512, 320)
  const mirror = new T.PerspectiveCamera()
  const clock = { value: 0 }
  const surface = new T.Mesh(
    new T.PlaneGeometry(145, 60),
    new T.ShaderMaterial({
      uniforms: { reflection: { value: reflection.texture }, clock },
      vertexShader: `
    varying vec4 clip;
    varying vec3 world;
    void main(){
      world=(modelMatrix*vec4(position,1.)).xyz;
      clip=projectionMatrix*viewMatrix*vec4(world,1.);
      gl_Position=clip;
    }`,
      fragmentShader: `
    uniform sampler2D reflection;
    uniform float clock;
    varying vec4 clip;
    varying vec3 world;
    void main(){
      vec2 uv=clip.xy/clip.w*.5+.5;
      vec2 p=world.xz;
      float a=sin(37.*p.y+2.1*clock+3.*sin(3.3*p.x+7.*p.y+clock));
      float b=sin(19.*p.y-1.7*clock+sin(4.*p.x-2.*p.y+clock)*2.);
      float c=sin(6.*p.x+53.*p.y+clock);
      float ripple=(a+b+.52*c)*.43;
      vec3 reflected=texture2D(reflection,vec2(1.-uv.x,uv.y)+vec2(.003*b,.019*ripple)).rgb;
      float view=normalize(cameraPosition-world).y;
      vec3 water=mix(vec3(.025,.122,.134),reflected,.6-.39*view);
      water+=.033*ripple+smoothstep(.88,1.08,ripple)*vec3(.6,.52,.31);
      gl_FragColor=vec4(water,1.);
      #include <colorspace_fragment>
    }`,
    }),
  )
  surface.rotation.x = -Math.PI / 2
  surface.position.set(0, -1.15, 5)
  scene.add(surface)
  return (camera, target, time, dirty) => {
    clock.value = time
    if (!dirty) return
    mirror.copy(camera)
    mirror.position.y = -2.3 - camera.position.y
    mirror.up.set(0, -1, 0)
    mirror.lookAt(target.x, -2.3 - target.y, target.z)
    surface.visible = false
    renderer.setRenderTarget(reflection)
    renderer.render(scene, mirror)
    renderer.setRenderTarget(null)
    surface.visible = true
  }
}
