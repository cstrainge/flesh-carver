//! An experiment: how fine a net over the skin has to be, and how many looks at the flesh it takes.
use flesh_kernel::*; use flesh_viewport::*; use glam::IVec3; use rayon::prelude::*; use std::{collections::HashMap,path::Path,sync::atomic::{AtomicU64,Ordering::Relaxed}};
static LOOKS:AtomicU64=AtomicU64::new(0);
fn d(f:&Field,p:Vec3)->f32{LOOKS.fetch_add(1,Relaxed);f.distance(p).value}
fn grad(f:&Field,p:Vec3,h:f32)->Vec3{let mut g=Vec3::ZERO;for w in [Vec3::new(1.,1.,1.),Vec3::new(1.,-1.,-1.),Vec3::new(-1.,1.,-1.),Vec3::new(-1.,-1.,1.)]{g+=w*d(f,p+w*h)} g/(4.*h)}
fn main(){
  let what=std::env::args().nth(1).unwrap();
  let s=match what.as_str(){"ogre"=>Studio::new(fat_ogre()),p=>Studio::open(flesh_creature::Document::open(Path::new(p)).unwrap()).unwrap()};
  let f=s.flesh(); let cam=OrbitCamera::framing(f.bounding_sphere()); let (lo,hi)=f.bounding_box(); let size=(hi-lo).max_element();
  let half=(f.bounding_sphere().1/cam.distance).min(0.99).asin().tan(); // about what the image is high
  let px=cam.distance*half*2.0/2160.0; // close to a pixel at 3840x2160
  println!("{what}: box {:?} distance {:.2} pixel {:.5}",hi-lo,cam.distance,px);
  for n in [256,512]{
    let h=size/n as f32; LOOKS.store(0,Relaxed); let t=std::time::Instant::now();
    // Boxes of cells that the skin may go through.
    let mut boxes:Vec<IVec3>=vec![IVec3::ZERO]; let mut side=n as i32;
    while side>1{ side/=2; boxes=boxes.par_iter().flat_map_iter(|b|(0..8).map(move|i|*b*2+IVec3::new(i&1,i>>1&1,i>>2&1))).filter(|b|{let c=lo+(b.as_vec3()+0.5)*side as f32*h; if (c-Vec3::splat(side as f32*h)).cmpgt(hi).any(){return false} d(f,c).abs()<side as f32*h*0.87*1.3}).collect(); }
    let find=LOOKS.load(Relaxed);
    let mut corners:Vec<IVec3>=boxes.par_iter().flat_map_iter(|b|(0..8).map(move|i|*b+IVec3::new(i&1,i>>1&1,i>>2&1))).collect(); corners.par_sort_unstable_by_key(|c|c.to_array()); corners.dedup();
    let vals:Vec<f32>=corners.par_iter().map(|c|d(f,lo+c.as_vec3()*h)).collect();
    let at:HashMap<IVec3,f32>=corners.iter().copied().zip(vals).collect();
    let verts:HashMap<IVec3,(Vec3,Vec3)>=boxes.par_iter().filter_map(|b|{
      let v:[f32;8]=std::array::from_fn(|i|at[&(*b+IVec3::new(i as i32&1,i as i32>>1&1,i as i32>>2&1))]);
      let (mut sum,mut k)=(Vec3::ZERO,0.); for i in 0..8usize{for a in 0..3{let j=i|1<<a; if j!=i&&(v[i]<0.)!=(v[j]<0.){let c=|i:usize|Vec3::new((i&1) as f32,(i>>1&1) as f32,(i>>2&1) as f32); sum+=c(i).lerp(c(j),v[i]/(v[i]-v[j]));k+=1.}}}
      if k==0.{return None} let mut p=lo+(b.as_vec3()+sum/k)*h; let g=grad(f,p,h*0.1); let away=d(f,p); p-=g.normalize_or_zero()*away.clamp(-h,h)/g.length().max(0.5); let g=grad(f,p,h*0.1).normalize_or_zero(); Some((*b,(p,g)))}).collect();
    let looks=LOOKS.load(Relaxed); let took=t.elapsed();
    let mut errs:Vec<(f32,f32)>=verts.par_iter().flat_map_iter(|(b,(p,n0))|{let verts=&verts;let mut out=vec![]; for (x,y) in [(IVec3::X,IVec3::Y),(IVec3::Y,IVec3::Z),(IVec3::Z,IVec3::X)]{ if let (Some(q),Some(r))=(verts.get(&(*b+x)),verts.get(&(*b+x+y))){ let c=(*p+q.0+r.0)/3.; let nn=(*n0+q.1+r.1).normalize_or_zero(); let g=grad(f,c,h*0.1).normalize_or_zero(); out.push((d(f,c).abs(),nn.angle_between(g).to_degrees()))}} out}).collect();
    let k=errs.len(); let mut pick=|i:usize|{errs.sort_by(|a,b|if i==0{a.0.total_cmp(&b.0)}else{a.1.total_cmp(&b.1)}); let g=|q:f32|{let e=errs[((k-1) as f32*q) as usize]; if i==0{e.0}else{e.1}}; [g(0.5),g(0.95),g(0.99)]};
    let e=pick(0).map(|e|e/px); let a=pick(1);
    println!("n {n} points {:>8} looks {:>9} (finding {find}) in {:?} | off by px at zoom 1: median {:.2} 95% {:.2} 99% {:.2} | normal off: {:.2}° {:.1}° {:.1}°",verts.len(),looks,took,e[0],e[1],e[2],a[0],a[1],a[2]);
  }
}
