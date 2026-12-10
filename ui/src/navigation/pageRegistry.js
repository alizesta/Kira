/** Navigation metadata. Preview pages never fabricate unavailable functionality. */
export const PAGE_REGISTRY=Object.freeze({
 chat:Object.freeze({id:"chat",label:{fa:"گفت‌وگو",en:"Chat"},status:"available"}),
 memories:Object.freeze({id:"memories",label:{fa:"حافظه",en:"Memories"},status:"available"}),
 home:Object.freeze({id:"home",label:{fa:"خانه",en:"Home"},status:"available"}),
 gallery:Object.freeze({id:"gallery",label:{fa:"گالری",en:"Gallery"},status:"available"}),
 voice:Object.freeze({id:"voice",label:{fa:"صدا",en:"Voice"},status:"available"}),
 settings:Object.freeze({id:"settings",label:{fa:"تنظیمات",en:"Settings"},status:"available"}),
});
export function resolvePage(pageId){return PAGE_REGISTRY[pageId]??null;}
